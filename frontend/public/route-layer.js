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
    for (const {path, walk, stops} of legs) {
        data.push({type: 'Feature', properties: {walk},
            geometry: {type: 'LineString', coordinates: decodePath(path)}});
        stops.forEach((coordinates, i) => {
            const end = i === 0 || i === stops.length - 1;
            const last = legs.at(-1).stops.at(-1) === coordinates;
            data.push({type: 'Feature', properties: {end, last}, geometry: {type: 'Point', coordinates}});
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
        sources: {
            base: {type: 'vector', url: 'https://tiles.openfreemap.org/planet'},
            dem: terrain,
            relief: {...terrain},
            approach: {type: 'geojson', data: {type: 'FeatureCollection', features: []}},
            route: {type: 'geojson', data, tolerance: 0.2}
        },
        terrain: {source: 'dem', exaggeration: 1.2},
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
            {...base('buildings', 'fill-extrusion', 'building', {
                'fill-extrusion-color': '#d4d9de',
                'fill-extrusion-base': ['coalesce', ['get', 'render_min_height'], 0],
                'fill-extrusion-height': ['coalesce', ['get', 'render_height'], 5],
                'fill-extrusion-opacity': .85
            }), minzoom: 13, filter: ['!=', ['get', 'hide_3d'], true]},
            {...line('approach-halo', {'line-color':'#fff', 'line-width': 6}), source: 'approach'},
            {...line('approach-path', {'line-color':'#00816e', 'line-width': 3.5}), source: 'approach'},
            line('halo', {'line-color': '#ffffff', 'line-width': 6, 'line-opacity': .93}),
            {...line('rides', {'line-color': '#225dc8', 'line-width': 3.5}),
                filter: ['==', 'walk', false]},
            {...line('walks', {'line-color': '#475e82', 'line-width': 3, 'line-dasharray': [1,2]}),
                filter: ['==', 'walk', true]},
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

function camera(lib, data, container, vehicles = []) {
    const bounds = new lib.LngLatBounds();
    for (const item of data.features) {
        if (item.geometry.type === 'LineString') {
            for (const pos of item.geometry.coordinates) bounds.extend(pos);
        }
    }
    for (const point of vehicles) bounds.extend(point);
    const nw = lib.MercatorCoordinate.fromLngLat(bounds.getNorthWest());
    const se = lib.MercatorCoordinate.fromLngLat(bounds.getSouthEast());
    const scale = Math.min((container.clientWidth - 44) / (se.x - nw.x),
        (container.clientHeight - 64) / (se.y - nw.y));
    return {center: bounds.getCenter(), zoom: Math.min(16, Math.log2(scale / 512)), pitch: 40};
}

export async function drawRoute(host, legs, signal) {
    const data = features(legs);
    const lib = await loadMapLibre();
    if (signal.aborted) return;
    host.innerHTML = `
        <div class="route-canvas" aria-hidden="true"></div>
        <button type="button" class="route-overview" hidden>Heile ruta</button>
        <details class="map-credits">
            <summary aria-label="Kartkjelder" title="Kartkjelder">i</summary>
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
    const map = new lib.Map({
        container, style: routeStyle(data), ...camera(lib, data, container),
        interactive: false, attributionControl: false, renderWorldCopies: false,
        pixelRatio: Math.min(devicePixelRatio, 1.5), maxTileCacheSize: 36, fadeDuration: 0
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
    const fitRoute = () => map.jumpTo({...camera(lib, wholeRoute, container, positions.map(p => p.point)),
        bearing: 0, elevation: 0});
    const focus = new lib.Marker({element: document.createElement('div')});
    focus.getElement().classList.add('map-focus');
    focus.getElement().setAttribute('aria-hidden', 'true');
    signal.addEventListener('abort', () => { focus.remove(); map.remove(); }, {once: true});
    const viewStop = center => {
        // Do not fly across the city and load intermediate tiles on each tap.
        // The initial low-resolution DEM may be refined after zooming in.
        map.jumpTo({center, pitch: 54, zoom: 16.35, bearing: -22,
            elevation: map.queryTerrainElevation(center) ?? 0});
    };
    host.parentElement.addEventListener('click', event => {
        const stop = event.target.closest('button[data-point]');
        if (!stop) return;
        if (host.dataset.selected === stop.dataset.point) {
            overview.click();
            return;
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
    });
    resize.observe(container);
    signal.addEventListener('abort', () => resize.disconnect(), {once: true});

    await new Promise((resolve, reject) => {
        map.on('error', event => {
            if (event.sourceId === 'base' || !event.sourceId) reject(event.error);
        });
        map.once('load', resolve);
        signal.addEventListener('abort', () => reject(signal.reason), {once: true});
    });

    // Camera changes are local to this map. A stop selected by the user always
    // takes precedence over incoming vehicle updates.
    function locate(next, requested) {
        const hadPositions = positions.length > 0;
        positions = next;
        if (requested) {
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
            return x < 18 || y < 18 || x > container.clientWidth - 18 || y > container.clientHeight - 40;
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
    if (host.dataset.services !== '[]') {
        import('./vehicles.js').then(({trackVehicles}) => {
            if (!signal.aborted) trackVehicles(host, map, lib, signal, locate, showApproach);
        }).catch(() => {}); // Positions are optional even when the map works.
    }
}
