import {text} from './map-language.js';

// Device fixes belong to one visible map. The only coordinate upload is the
// explicitly confirmed, one-shot walk request below.
const earth = 40075017;
const radians = Math.PI / 180;

export function metres(a, b) {
    const dx = (b[0] - a[0]) * Math.cos((a[1] + b[1]) * radians / 2);
    return Math.hypot(dx, b[1] - a[1]) * earth / 360;
}

// North up, pitch zero. Scale the accuracy circle with latitude and zoom.
export function radiusPixels({point, accuracy}, zoom) {
    return accuracy * 512 * 2 ** zoom / (earth * Math.cos(point[1] * radians));
}

export function watchTraveller(geo, signal, update, fail) {
    let id, expiry;
    const stop = () => {
        clearTimeout(expiry);
        if (id !== undefined) geo.clearWatch(id);
        id = undefined;
    };
    signal.addEventListener('abort', stop, {once: true});
    function error(e) {
        if (signal.aborted) return;
        stop();
        fail(e?.code === 1 ? text('Gje Kyss tilgang til posisjon i nettlesaren.', 'Ruhusu Kyss kupata mahali ulipo katika kivinjari.') :
            text('Fann ikkje posisjonen. Prøv på nytt.', 'Mahali ulipo hapakupatikana. Jaribu tena.'));
    }
    try {
        geo ??= globalThis.navigator?.geolocation;
        id = geo.watchPosition(({coords, timestamp}) => {
            if (signal.aborted) return;
            const {longitude, latitude, accuracy, heading, speed} = coords;
            const age = Date.now() - timestamp;
            if (!(age < 60000 && Number.isFinite(latitude) && Math.abs(latitude) <= 85 &&
                Number.isFinite(longitude) && Math.abs(longitude) <= 180 &&
                Number.isFinite(accuracy) && accuracy > 0)) return error();
            clearTimeout(expiry);
            expiry = setTimeout(error, 60000 - Math.max(age, 0));
            update({point: [longitude, latitude], accuracy,
                heading: speed > .6 && Number.isFinite(heading) ? heading : null});
        }, error, {enableHighAccuracy: true, maximumAge: 5000, timeout: 20000});
    } catch { error(); }
}

// Reuse the planner's actual first walk when it agrees with both the
// current fix and the boarding point. A transfer walk belongs to another leg.
export function approachWalk(legs, target, fix, decodePath) {
    if (!legs[0]?.walk || fix.accuracy > 75 || (!target && legs.length !== 1)) return;
    const points = decodePath(legs[0].path);
    if (metres(points[0], fix.point) > 40) return;
    if (target && metres(points.at(-1), target.point) > 20) return;
    return {points, planned:true};
}

export function installLocation({host, map, lib, signal, legs, decodePath, enter, leave, reset,
    geo}) {
    const target = JSON.parse(host.dataset.boarding || 'null');
    const actions = host.querySelector('.map-actions');
    actions.insertAdjacentHTML('afterbegin', `
        <button type="button" class="find-me">
            <svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true">
                <path d="M12 1v4m0 14v4M1 12h4m14 0h4"/><circle cx="12" cy="12" r="8"/>
                <circle cx="12" cy="12" r="3" fill="currentColor"/>
            </svg>
            <span>${text('Vis meg', 'Nionyeshe', 'Niko wapi?')}</span>
        </button>
        <button type="button" class="end-location" hidden aria-label="${text('Slå av posisjon', 'Zima ufuatiliaji wa eneo')}" title="${text('Slå av posisjon', 'Zima ufuatiliaji wa eneo')}">×</button>`);
    const locate = actions.querySelector('.find-me');
    const label = locate.querySelector('span');
    const close = actions.querySelector('.end-location');
    const panel = document.createElement('div');
    panel.className = 'walk-panel';
    panel.hidden = true;
    panel.innerHTML = `
        <div class="walk-main">
            <div class="walk-destination"><strong></strong><span></span></div>
            <button type="button" class="walk-request" hidden>${text('Gangrute', 'Njia ya kutembea')}</button>
        </div>
        <div class="walk-confirm" hidden>
            <span>${text('Dele posisjonen din med TfL via Kyss for denne gangruta?', 'Je, Kyss itume mahali ulipo kwa TfL ili kupata njia ya kutembea?')}</span>
            <button type="button">${text('Avbryt', 'Ghairi')}</button><button type="button">${text('Ja, hent', 'Ndiyo, tafuta')}</button>
        </div>
        <div class="walk-note" role="status"></div>`;
    host.append(panel);
    const main = panel.querySelector('.walk-main');
    const note = panel.querySelector('.walk-note');
    const walk = panel.querySelector('.walk-request');
    const confirm = panel.querySelector('.walk-confirm');
    const [cancel, accept] = confirm.querySelectorAll('button');
    const name = main.querySelector('strong');
    const direction = main.querySelector('span');
    const sign = document.createElement('div');
    sign.className = 'boarding-pin';
    if (target) {
        sign.textContent = target.letter || '●';
        sign.title = name.textContent = target.name;
        direction.textContent = [target.code, target.towards && text('mot ', 'kuelekea ', 'inaenda ') + target.towards].filter(Boolean).join(' ');
    }
    const pin = new lib.Marker({element: sign, anchor: 'bottom'});
    sign.setAttribute('aria-hidden', 'true');
    const dot = document.createElement('div');
    dot.className = 'traveller-dot';
    dot.setAttribute('aria-hidden', 'true');
    const here = new lib.Marker({element: dot, subpixelPositioning: true});
    let session, fix, route, error, pending, moved;
    function walkingStyle(enabled) {
        for (const id of ['street-names','street-width','footprints']) {
            map.setLayoutProperty(id, 'visibility', enabled ? 'visible' : 'none');
        }
        // An itinerary's walk may start at a different address.
        for (const id of ['walks','buildings']) {
            map.setLayoutProperty(id, 'visibility', enabled ? 'none' : 'visible');
        }
        map.setFilter('halo', enabled ? ['==','walk',false] : ['==','$type','LineString']);
    }
    const blank = {type: 'FeatureCollection', features: []};
    function path(coordinates) {
        if (!map.getSource('footpath')) {
            if (!coordinates) return;
            map.addSource('footpath', {type:'geojson', data:blank, tolerance:0});
            for (const [id, color, width] of [['walk-outline','#fff',9], ['walk-path','#7823ab',5]]) {
                map.addLayer({id, type:'line', source:'footpath',
                    layout:{'line-cap':'round','line-join':'round'},
                    paint:{'line-color':color,'line-width':width}}, 'stops');
            }
        }
        map.getSource('footpath').setData(coordinates ?
            {type:'Feature',properties:{},geometry:{type:'LineString',coordinates}} : blank);
    }

    function circle() {
        if (!fix) return;
        const radius = radiusPixels(fix, map.getZoom());
        dot.style.setProperty('--radius', Math.min(radius, 4000) + 'px');
        dot.style.setProperty('--heading', (fix.heading || 0) + 'deg');
        dot.toggleAttribute('data-moving', fix.heading !== null);
    }
    map.on('zoom', circle);
    map.on('movestart', e => { if (e.originalEvent) moved = true; });
    host.querySelector('.map-zoom').addEventListener('click', () => { moved = true; }, {signal});

    const distance = () => fix && target ? metres(fix.point, target.point) : Infinity;
    const canWalk = () => target?.london && distance() <= 3000 && fix.accuracy <= 75;
    function frame() {
        if (!session) return;
        moved = false;
        if (!fix && !target) return;
        const bounds = new lib.LngLatBounds();
        if (fix) bounds.extend(fix.point);
        if (target && (!fix || distance() <= 3000)) bounds.extend(target.point);
        if (route && (!target || !fix || distance() <= 3000)) for (const point of route.points) bounds.extend(point);
        // Leave room for the sign above its exact anchor, the zoom control
        // and the journey sheet. Use jumpTo to avoid fetching tiles in flight.
        const box = host.getBoundingClientRect();
        const top = actions.getBoundingClientRect().bottom - box.top + 38;
        const bottom = panel.hidden ? 52 : box.bottom - panel.getBoundingClientRect().top + 16;
        const padding = {left: 32, right: 62, top, bottom};
        const height = Math.max(36, box.height - top - bottom);
        const nw = lib.MercatorCoordinate.fromLngLat(bounds.getNorthWest());
        const se = lib.MercatorCoordinate.fromLngLat(bounds.getSouthEast());
        const scale = Math.min((box.width - 94) / (se.x - nw.x), height / (se.y - nw.y));
        const precision = fix ? Math.log2(Math.min(100, height * .6) / radiusPixels(fix, 0)) : 18;
        const zoom = Math.min(19, Math.max(11, precision), Math.log2(scale / 512));
        map.jumpTo({center:bounds.getCenter(), zoom, bearing:0, pitch:0, elevation:0, padding});
        circle();
    }

    function render() {
        const far = target && fix && distance() > 3000;
        const warning = target && fix?.accuracy > 12 ? text('GPS kan vise feil side av vegen. Sjekk skiltet.', 'GPS inaweza kuonyesha upande usio sahihi wa barabara. Angalia kibao.') : '';
        const summary = route?.planned ? text('Gangveg frå reiseplanen', 'Njia ya kutembea katika mpango wa safari', 'Njia ya kutembea kwa hii trip') :
            route ? route.distance + ' m · ' + route.minutes + text(' min frå start', ' dk tangu mwanzo', ' min kutoka start') : '';
        const status = error || (!fix ? text('Finn posisjonen din …', 'Inatafuta mahali ulipo …', 'Tunacheki uko wapi …') : far ?
            text('Over 3 km til stoppet.', 'Kituo kiko zaidi ya km 3 kutoka hapa.', 'Stage iko zaidi ya km 3 kutoka hapa.') : [summary, warning].filter(Boolean).join(' · '));
        if (note.textContent !== status) note.textContent = status;
        panel.hidden = !target && !status;
        main.hidden = !target || !confirm.hidden;
        label.textContent = error && !fix ? text('Prøv igjen', 'Jaribu tena') : fix ? '±' + Math.ceil(fix.accuracy) + ' m' : text('Finn meg', 'Nitafute', 'Niko wapi?');
        locate.setAttribute('aria-label', fix ? text('Sentrer kartet på meg, presisjon ', 'Niweke katikati ya ramani, usahihi wa mita ') +
            Math.ceil(fix.accuracy) + text(' meter', '') : label.textContent);
        walk.hidden = !canWalk();
        walk.disabled = pending;
        walk.textContent = pending ? text('Hentar …', 'Inapakia …', 'Inaload …') : route ? text('Ny gangrute', 'Njia mpya ya kutembea') : text('Gangrute', 'Njia ya kutembea');
    }
    function stop() {
        if (!session) return;
        session.abort();
        session = fix = route = error = null;
        pending = false;
        here.remove();
        pin.remove();
        panel.hidden = confirm.hidden = close.hidden = true;
        host.removeAttribute('data-locating');
        label.textContent = text('Vis meg', 'Nionyeshe', 'Niko wapi?');
        locate.removeAttribute('aria-label');
        path(null);
        walkingStyle(false);
        leave();
    }
    function start() {
        session = new AbortController();
        host.setAttribute('data-locating', '');
        close.hidden = false;
        enter();
        walkingStyle(true);
        const current = session.signal;
        const observer = new IntersectionObserver(([entry]) => {
            if (!current.aborted && !entry.isIntersecting) reset();
        });
        observer.observe(host);
        current.addEventListener('abort', () => observer.disconnect(), {once:true});
        if (target) {
            pin.setLngLat(target.point).addTo(map);
            sign.setAttribute('role', 'presentation');
            sign.tabIndex = -1;
        }
        render();
        frame();
        watchTraveller(geo, session.signal, next => {
            const centre = !moved && (!fix || next.accuracy < fix.accuracy / 2 ||
                (target && (distance() <= 3000) !== (metres(next.point, target.point) <= 3000)));
            here.setLngLat(next.point);
            if (!fix) {
                here.addTo(map);
                dot.setAttribute('role', 'presentation');
                dot.tabIndex = -1;
                route = approachWalk(legs, target, next, decodePath);
                if (route) path(route.points);
            }
            fix = next;
            if (!canWalk()) confirm.hidden = true;
            render();
            circle();
            const {x,y} = map.project(fix.point);
            const bounds = map.getPadding();
            if (centre || (!moved && (x < 14 || x > host.clientWidth - 14 ||
                y < bounds.top - 24 || y > host.clientHeight - bounds.bottom + 8))) frame();
        }, message => {
            error = message;
            session.abort();
            here.remove();
            fix = null;
            confirm.hidden = true;
            render();
            frame();
        });
    }

    locate.addEventListener('click', () => {
        if (fix) return frame();
        if (session) stop();
        start();
    }, {signal});
    close.addEventListener('click', reset, {signal});
    host.addEventListener('maphide', () => { if (session) reset(); }, {signal});
    window.addEventListener('pagehide', () => { if (session) reset(); }, {signal});
    signal.addEventListener('abort', () => session?.abort(), {once:true});

    walk.addEventListener('click', () => {
        confirm.hidden = false;
        main.hidden = true;
        cancel.focus({preventScroll:true});
    }, {signal});
    cancel.addEventListener('click', () => {
        confirm.hidden = true;
        render();
        walk.focus({preventScroll:true});
    }, {signal});
    accept.addEventListener('click', async () => {
        if (!canWalk() || pending || confirm.hidden) return;
        confirm.hidden = true;
        pending = true;
        error = route = null;
        path(null);
        render();
        const current = session.signal;
        const rounded = point => point.map(n => Number(n.toFixed(5)));
        try {
            const response = await fetch('/api/london/walk', {
                method:'POST', cache:'no-store', referrerPolicy:'no-referrer', signal:current,
                headers:{'Content-Type':'application/json'},
                body:JSON.stringify({from:rounded(fix.point), to:rounded(target.point)})
            });
            if (!response.ok) throw new Error();
            const data = await response.json();
            if (current.aborted) return;
            route = {...data, points:decodePath(data.path)};
            path(route.points);
        } catch {
            if (current.aborted) return;
            error = text('Fann inga gangrute. Sjekk skiltet ved stoppet.', 'Hakuna njia ya kutembea iliyopatikana. Angalia kibao cha kituo.', 'Hatujapata njia ya kutembea. Cheki kibao kwa stage.');
        }
        pending = false;
        render();
        frame();
        walk.focus({preventScroll:true});
    }, {signal});

    return {get active() { return !!session; }, stop, resize:frame};
}
