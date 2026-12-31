import {text} from './map-language.js';

import {installLocation} from './location.js';

// Loaded only by an expanded, visible journey. Never send a trip to a map API:
// the tile providers only receive the map tile coordinates.
let library;
function loadMapLibre() {
    if (!library) {
        library = new Promise((resolve, reject) => {
            const script = document.createElement('script');
            script.src = 'https://cdn.jsdelivr.net/npm/maplibre-gl@5.24.2/dist/maplibre-gl.js';
            script.integrity = 'sha384-X6kbdejl82fAIaiA17OIV7LfhWyT6rQvwuUjE6h1+vcrMM+DMjVkzy6lgHDrNksF';
            script.crossOrigin = 'anonymous';
            script.referrerPolicy = 'no-referrer';
            script.fetchPriority = 'low';
            script.onload = () => resolve(window.maplibregl);
            script.onerror = () => { library = null; reject(new Error('MapLibre')); };
            document.head.append(script);
        });
    }
    return library;
}

// Entur uses signed, delta-encoded lat/lon in units of 1e-5 degrees.
// MapLibre and GeoJSON use the opposite coordinate order.
export function decodePath(encoded) {
    let cursor = 0;
    function delta() {
        let value = 0;
        for (let shift = 0; shift < 30; shift += 5) {
            const byte = encoded.charCodeAt(cursor++) - 63;
            if (!(byte >= 0 && byte < 64)) break;
            value |= (byte & 31) << shift;
            if (byte < 32) return (value >>> 1) ^ -(value & 1);
        }
        throw new Error('Invalid polyline');
    }
    const path = [];
    let lat = 0, lon = 0;
    while (cursor < encoded.length) {
        lat += delta();
        lon += delta();
        if (Math.abs(lon) > 180e5 || Math.abs(lat) > 85.05113e5) throw new Error('Invalid coordinate');
        path.push([lon / 1e5, lat / 1e5]);
    }
    if (path.length < 2) throw new Error('Incomplete polyline');
    return path;
}

function features(legs) {
    const data = [];
    let index = 0;
    for (const {path, walk, stops} of legs) {
        data.push({type: 'Feature', properties: {walk},
            geometry: {type: 'LineString', coordinates: decodePath(path)}});
        stops.forEach((coordinates, i) => {
            const end = i === 0 || i === stops.length - 1;
            const last = legs.at(-1).stops.at(-1) === coordinates;
            data.push({type: 'Feature', properties: {end, last, index: index++}, geometry: {type: 'Point', coordinates}});
        });
    }
    return {type: 'FeatureCollection', features: data};
}

const terrain = {
    type: 'raster-dem', encoding: 'terrarium', tileSize: 256, maxzoom: 12,
    tiles: ['https://s3.amazonaws.com/elevation-tiles-prod/terrarium/{z}/{x}/{y}.png']
};

function routeStyle(data) {
    const base = (id, type, layer, paint) => ({id, type, source: 'base', 'source-layer': layer, paint});
    const line = (id, paint) => ({
        id, type: 'line', source: 'route', filter: ['==', '$type', 'LineString'],
        layout: {'line-join': 'round', 'line-cap': 'round'}, paint
    });
    return {
        version: 8,
        glyphs: 'https://tiles.openfreemap.org/fonts/{fontstack}/{range}.pbf',
        sources: {
            base: {type: 'vector', url: 'https://tiles.openfreemap.org/planet'},
            dem: terrain,
            relief: {...terrain},
            forecast: {type: 'geojson', data: {type: 'FeatureCollection', features: []}},
            approach: {type: 'geojson', data: {type: 'FeatureCollection', features: []}},
            route: {type: 'geojson', data, tolerance: 0.2}
        },
        layers: [
            {id: 'land', type: 'background', paint: {'background-color': '#ebeee7'}},
            base('forest', 'fill', 'landcover', {'fill-color': '#bedcc6', 'fill-opacity': .72}),
            base('parks', 'fill', 'park', {'fill-color': '#b7dbbf', 'fill-opacity': .6}),
            {id: 'shade', source: 'relief', type: 'hillshade', paint: {
                'hillshade-exaggeration': .42, 'hillshade-shadow-color': '#6d8e93',
                'hillshade-highlight-color': '#fffbe5'
            }},
            base('water', 'fill', 'water', {'fill-color': '#a6d5ed'}),
            base('streams', 'line', 'waterway', {'line-color': '#a6d5ed', 'line-width': 1.4}),
            base('roads', 'line', 'transportation', {
                'line-color': '#ffffff', 'line-opacity': .87,
                'line-width': ['interpolate', ['linear'], ['zoom'], 10, .55, 14, 1.6, 17, 5]
            }),
            {...base('street-width', 'line', 'transportation', {
                'line-color': '#fff',
                'line-width': ['interpolate', ['exponential', 2], ['zoom'], 14, 1.5, 19, 46]
            }), minzoom: 14, layout: {visibility:'none', 'line-join':'round'},
                filter: ['in','class','primary','secondary','tertiary','minor','residential','trunk']},
            {...base('footprints', 'fill', 'building', {'fill-color':'#d9dfe5'}),
                minzoom: 14, layout: {visibility:'none'}},
            {...base('buildings', 'fill-extrusion', 'building', {
                'fill-extrusion-color': '#d4d9de',
                'fill-extrusion-base': ['coalesce', ['get', 'render_min_height'], 0],
                'fill-extrusion-height': ['coalesce', ['get', 'render_height'], 5],
                'fill-extrusion-opacity': ['interpolate', ['linear'], ['zoom'], 13.7, 0, 14.6, .85]
            }), minzoom: 13, filter: ['!=', ['get', 'hide_3d'], true]},
            {id: 'street-names', type: 'symbol', source: 'base', 'source-layer': 'transportation_name',
                minzoom: 14, layout: {
                    visibility: 'none', 'symbol-placement': 'line', 'symbol-spacing': 220,
                    'text-field': ['get', 'name'], 'text-font': ['Noto Sans Regular'],
                    'text-size': ['interpolate', ['linear'], ['zoom'], 14, 11, 18, 15],
                    'text-offset': [0, .72]
                }, paint: {'text-color': '#32445e', 'text-halo-color': '#ffffff', 'text-halo-width': 2}},
            {...line('approach-halo', {'line-color':'#fff', 'line-width': 6}), source: 'approach'},
            {...line('approach-path', {'line-color':'#00816e', 'line-width': 3.5}), source: 'approach'},
            line('halo', {'line-color': '#ffffff', 'line-width': 6, 'line-opacity': .93}),
            {...line('rides', {'line-color': '#225dc8', 'line-width': 3.5}),
                filter: ['==', 'walk', false]},
            {...line('walks', {'line-color': '#475e82', 'line-width': 3, 'line-dasharray': [1,2]}),
                filter: ['==', 'walk', true]},
            {...line('estimate-band', {'line-color':'#ffa728','line-width':18,'line-opacity':.36}), source:'forecast'},
            {...line('estimate-path', {'line-color':'#a44900','line-width':3.5,'line-dasharray':[2,1.5]}), source:'forecast'},
            {id: 'stops', type: 'circle', source: 'route', filter: ['==', '$type', 'Point'],
                paint: {
                    'circle-color': ['case', ['get', 'last'], '#164baf', '#fff'],
                    'circle-stroke-color': ['case', ['get', 'last'], '#fff', '#164baf'],
                    'circle-stroke-width': ['case', ['get', 'end'], 2.8, 1.2],
                    'circle-radius': ['case', ['get', 'end'], 4.6, 2]
                }}
        ]
    };
}

// A dead band prevents a jittery pinch near street scale toggling 3D repeatedly.
export function tilted(zoom, wasTilted) {
    return zoom >= (wasTilted ? 13.7 : 14.6);
}

function camera(lib, data, container, padding, vehicles = []) {
    const bounds = new lib.LngLatBounds();
    for (const item of data.features) {
        if (item.geometry.type === 'LineString') {
            for (const pos of item.geometry.coordinates) bounds.extend(pos);
        }
    }
    for (const point of vehicles) bounds.extend(point);
    const nw = lib.MercatorCoordinate.fromLngLat(bounds.getNorthWest());
    const se = lib.MercatorCoordinate.fromLngLat(bounds.getSouthEast());
    const width = Math.max(40, container.clientWidth - 108);
    const height = Math.max(40, container.clientHeight - padding.top - padding.bottom - 36);
    const scale = Math.min(width / (se.x - nw.x), height / (se.y - nw.y));
    // Keep an overview flat, including short services between close stops.
    return {center: bounds.getCenter(), zoom: Math.min(14.5, Math.log2(scale / 512)), pitch: 0, padding};
}

export async function drawRoute(host, legs, signal) {
    const standaloneEstimate = host.hasAttribute('data-estimate');
    const preview = estimate => features(estimate.sections.slice(0,3).map(({path}) =>
        ({path,walk:false,stops:decodePath(path).slice(-1)})));
    let data = standaloneEstimate ? preview(JSON.parse(host.dataset.estimate)) : features(legs);
    const lib = await loadMapLibre();
    if (signal.aborted) return;
    host.innerHTML = `
        <div class="route-canvas"></div>
        <div class="map-zoom">
            <button type="button" aria-label="${text('Zoom inn', 'Kuza')}">+</button>
            <output aria-label="${text('Kartvisning', 'Mwonekano wa ramani', 'View ya map')}">2D</output>
            <button type="button" aria-label="${text('Zoom ut', 'Punguza')}">−</button>
        </div>
        <div class="map-actions">
            <button type="button" class="route-overview" hidden>${text('Heile ruta', 'Njia nzima', 'Route yote')}</button>
        </div>
        <details class="map-credits">
            <summary aria-label="${text('Kartkjelder', 'Vyanzo vya ramani', 'Data ya map')}" title="${text('Kartkjelder', 'Vyanzo vya ramani', 'Data ya map')}">i</summary>
            <div>
                <a href="https://openfreemap.org/" target="_blank" rel="noreferrer">OpenFreeMap</a>
                <a href="https://openmaptiles.org/" target="_blank" rel="noreferrer">© OpenMapTiles</a>
                <a href="https://www.openstreetmap.org/copyright" target="_blank" rel="noreferrer">© OpenStreetMap</a>
                <a href="https://github.com/tilezen/joerd/blob/master/docs/attribution.md" target="_blank" rel="noreferrer">Mapzen · © Kartverket · Copernicus</a>
            </div>
        </details>`;
    host.setAttribute('data-active', '');
    const container = host.querySelector('.route-canvas');
    const overview = host.querySelector('.route-overview');
    const full = !!host.closest('.trip-detail-content');
    const sheet = host.parentElement.querySelector('.route-sheet');
    const mode = host.querySelector('.map-zoom output');
    const standalone = !!host.closest('.transit');
    const padding = () => {
        if (standalone) return {top: 10, bottom: 22, left: 0, right: 0};
        if (!full) return {top: 48, bottom: 74, left: 0, right: 0};
        const height = container.clientHeight;
        const dock = Math.max(0, Math.min(height * .52,
            Math.round(container.getBoundingClientRect().bottom - sheet.getBoundingClientRect().top)));
        host.style.setProperty('--dock', dock + 'px');
        return {top: 62, bottom: dock + 40, left: 0, right: 0};
    };
    const map = new lib.Map({
        container, style: routeStyle(data), ...camera(lib, data, container, padding()),
        interactive: true, cooperativeGestures: !full, touchPitch: false, dragRotate: false,
        maxZoom: 19, maxPitch: 54, attributionControl: false, renderWorldCopies: false,
        locale: {
            'Map.Title': 'Rutekart',
            'CooperativeGesturesHandler.MobileHelpText': text('Bruk to fingrar for å flytte kartet', 'Tumia vidole viwili kusogeza ramani', 'Sogeza map na vidole viwili'),
            'CooperativeGesturesHandler.MacHelpText': text('Hald ⌘ og rull for å zoome', 'Shikilia ⌘ na usogeze gurudumu ili kukuza au kupunguza'),
            'CooperativeGesturesHandler.WindowsHelpText': text('Hald Ctrl og rull for å zoome', 'Shikilia Ctrl na usogeze gurudumu ili kukuza au kupunguza')
        },
        pixelRatio: Math.min(devicePixelRatio, 1.5), maxTileCacheSize: 36, fadeDuration: 0
    });
    map.touchZoomRotate.disableRotation();
    map.keyboard.disableRotation();
    const duration = matchMedia('(prefers-reduced-motion: reduce)').matches ? 0 : 320;
    let in3d = false;
    let traveller;
    function perspective(next, animate) {
        if (next !== in3d) {
            in3d = next;
            mode.value = next ? '3D' : '2D';
            map.setTerrain(next ? {source: 'dem', exaggeration: 1.15} : null);
        }
        const pitch = next ? 48 : 0;
        if (Math.abs(map.getPitch() - pitch) > .1) {
            map.easeTo({pitch, duration: animate ? duration : 0});
        }
    }
    // Apply once the gesture settles, so pitch changes never interrupt a pinch.
    map.on('zoomend', () => {
        if (!signal.aborted && !overview.hidden && !traveller?.active) perspective(tilted(map.getZoom(), in3d), true);
    });
    let positions = [];
    let following = null;
    function follow(id) {
        following = id;
        for (const button of host.querySelectorAll('.vehicle-controls button')) {
            button.setAttribute('aria-pressed', String(button.dataset.trip === id));
        }
    }
    let wholeRoute = data;
    const fitRoute = () => {
        if (in3d) perspective(false, false);
        map.jumpTo({...camera(lib, wholeRoute, container, padding(), positions.map(p => p.point)),
            bearing: 0, elevation: 0});
    };
    const focus = new lib.Marker({element: document.createElement('div')});
    focus.getElement().classList.add('map-focus');
    focus.getElement().setAttribute('aria-hidden', 'true');
    signal.addEventListener('abort', () => { focus.remove(); map.remove(); }, {once: true});
    const viewStop = center => {
        // Do not fly across the city and load intermediate tiles on each tap.
        // The initial low-resolution DEM may be refined after zooming in.
        perspective(true, false);
        map.jumpTo({center, pitch: 48, zoom: 16.35, bearing: 0,
            elevation: map.queryTerrainElevation(center) ?? 0});
    };
    function manual() {
        follow(null);
        overview.hidden = false;
        if (host.dataset.selected) {
            delete host.dataset.selected;
            focus.remove();
            host.dispatchEvent(new Event('change', {bubbles: true}));
        }
    }
    map.on('movestart', event => { if (event.originalEvent) manual(); });
    for (const [i, button] of host.querySelectorAll('.map-zoom button').entries()) {
        button.addEventListener('click', () => {
            manual();
            map.zoomTo(map.getZoom() + (i ? -1 : 1), {duration: Math.min(210, duration)});
        }, {signal});
    }
    host.parentElement.addEventListener('click', event => {
        const stop = event.target.closest('button[data-point]');
        if (!stop) return;
        traveller?.stop();
        if (host.dataset.selected === stop.dataset.point) {
            overview.click();
            return;
        }
        if (!full && host.getBoundingClientRect().top < -60) {
            host.scrollIntoView({block: 'center', behavior: duration ? 'smooth' : 'instant'});
        }
        follow(null);
        const center = stop.dataset.point.split(',').map(Number);
        focus.setLngLat(center).addTo(map);
        overview.hidden = false;
        host.dataset.selected = stop.dataset.point;
        host.dispatchEvent(new Event('change', {bubbles: true}));
        viewStop(center);
        map.once('idle', () => {
            if (!signal.aborted && host.dataset.selected === stop.dataset.point) viewStop(center);
        });
    }, {signal});
    overview.addEventListener('click', () => {
        traveller?.stop();
        follow(null);
        overview.hidden = true;
        delete host.dataset.selected;
        host.dispatchEvent(new Event('change', {bubbles: true}));
        focus.remove();
        fitRoute();
    }, {signal});
    const resize = new ResizeObserver(() => {
        map.resize();
        if (overview.hidden) fitRoute();
        else if (traveller?.active) { padding(); traveller.resize(); }
        else map.setPadding(padding());
    });
    resize.observe(container);
    if (full) resize.observe(sheet);
    signal.addEventListener('abort', () => resize.disconnect(), {once: true});

    await new Promise((resolve, reject) => {
        map.on('error', event => {
            if (event.sourceId === 'base' || !event.sourceId) reject(event.error);
        });
        map.once('load', resolve);
        signal.addEventListener('abort', () => reject(signal.reason), {once: true});
    });

    traveller = installLocation({
        host, map, lib, signal, legs, decodePath,
        enter() {
            manual();
            perspective(false, false);
            host.dispatchEvent(new Event('change', {bubbles:true}));
        },
        leave() {
            host.dispatchEvent(new Event('change', {bubbles:true}));
            map.setPadding(padding());
        },
        reset() { overview.click(); }
    });
    const ids = JSON.parse(host.dataset.stopIds || '[]');
    if (ids.some(Boolean)) {
        map.on('mouseenter', 'stops', () => { map.getCanvas().style.cursor = 'pointer'; });
        map.on('mouseleave', 'stops', () => { map.getCanvas().style.cursor = ''; });
        map.on('click', event => {
            if (event.originalEvent?.target?.closest('.vehicle-marker')) return;
            const id = closestStop(map, event.point, ids);
            if (id) host.visit('#stopp/' + encodeURIComponent(id));
        });
    }

    // Camera changes are local to this map. A stop selected by the user always
    // takes precedence over incoming vehicle updates.
    function locate(next, requested) {
        const hadPositions = positions.length > 0;
        positions = next;
        if (requested) {
            traveller.stop();
            if (following === requested) return overview.click();
            follow(requested);
            focus.remove();
            overview.hidden = false;
            delete host.dataset.selected;
            host.dispatchEvent(new Event('change', {bubbles: true}));
        }
        if (following) {
            const target = positions.find(p => p.id === following);
            if (!target) return overview.click();
            if (target.estimated) {
                // Avoid implying building-level precision for inferred positions.
                if (in3d) perspective(false,false);
                map.jumpTo({center:target.point,zoom:14.3,pitch:0,bearing:0});
                return;
            }
            viewStop(target.point);
            // Refining the terrain on a long zoom can move the marker off
            // centre. Only correct the camera if this is still the latest fix.
            map.once('idle', () => {
                if (!signal.aborted && following === target.id && positions.includes(target)) {
                    viewStop(target.point);
                }
            });
        } else if (overview.hidden && (hadPositions !== !!positions.length || positions.some(p => {
            const {x, y} = map.project(p.point);
            const pad = map.getPadding();
            return x < 18 || y < pad.top || x > container.clientWidth - 18 || y > container.clientHeight - pad.bottom;
        }))) {
            fitRoute();
        }
    }
    function showApproach(paths) {
        const extra = [];
        for (const path of paths) {
            try {
                const coordinates = decodePath(path);
                extra.push({type: 'Feature', properties: {}, geometry: {type: 'LineString', coordinates}});
            } catch { /* Skip a broken link without inventing a straight connection. */ }
        }
        map.getSource('approach').setData({type: 'FeatureCollection', features: extra});
        wholeRoute = {type: 'FeatureCollection', features: [...data.features, ...extra]};
        if (overview.hidden) fitRoute();
    }
    const rides = JSON.parse(host.dataset.services || '[]');
    if (standaloneEstimate || rides.some(t=>t.london)) {
        let currentPath;
        const display = (prediction, approach) => {
            const path = prediction?.sections[0].path;
            if (path===currentPath) return;
            currentPath=path;
            const features=path ? [{type:'Feature',properties:{},geometry:{type:'LineString',coordinates:decodePath(path)}}] : [];
            map.getSource('forecast').setData({type:'FeatureCollection',features});
            if (standaloneEstimate && prediction) {
                data=preview(prediction);
                map.getSource('route').setData(data);
            }
            showApproach(approach);
        };
        import('./forecast.js').then(({trackEstimate})=>{
            if (!signal.aborted) trackEstimate(host,map,lib,signal,decodePath,locate,display,rides.filter(t=>t.london));
        }).catch(()=>{}); // The underlying route remains usable without predictions.
    } else if (rides.length) {
        import('./vehicles.js').then(({trackVehicles}) => {
            if (!signal.aborted) trackVehicles(host, map, lib, signal, locate, showApproach);
        }).catch(() => {}); // Positions are optional even when the map works.
    }
}

// In a dense cluster pick the nearest public stop in screen space, including in 3D.
export function closestStop(map, {x, y}, ids) {
    const radius = 12;
    const hits = map.queryRenderedFeatures([[x-radius, y-radius], [x+radius, y+radius]], {layers: ['stops']});
    let nearest;
    let distance = radius + 1;
    for (const {properties, geometry} of hits) {
        const id = ids[properties.index];
        if (!id) continue;
        const point = map.project(geometry.coordinates);
        const d = Math.hypot(point.x - x, point.y - y);
        if (d < distance) {
            distance = d;
            nearest = id;
        }
    }
    return nearest;
}
