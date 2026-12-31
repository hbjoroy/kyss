import {modeName, text} from './map-language.js';

// Keep position polling independent of both the map tiles and the stop times.
// Never substitute timetable interpolation for a reported vehicle location.
const refresh = 10_000;

export function upcoming(services, now) {
    const trips = new Map();
    for (const trip of services) {
        if (trip.end > now && (trip.arrival ?? trip.start) - now <= 10 * 60_000) {
            trips.set(trip.id, trip);
            if (trips.size === 2) break;
        }
    }
    return trips;
}

export function freshPositions(trips, reports, now) {
    return reports.flatMap(report => {
        const trip = trips.get(report.id);
        if (!trip || report.valid_until_ms <= now || now >= trip.end) return [];
        return [{
            ...trip, point: [report.longitude, report.latitude],
            ...(trip.athens ? {estimated: report.estimated === true, liveId: report.live_id} : {}),
            updated: report.updated_ms, expires: Math.min(report.valid_until_ms, trip.end)
        }];
    });
}

export function trackVehicles(host, map, lib, signal, locate, showApproach) {
    const onRun = !!host.closest('.run-card');
    const controls = document.createElement('div');
    controls.className = 'vehicle-controls';
    host.append(controls);
    const markers = new Map();
    let nextCheck = 0;
    let request;
    let reports = [];
    let current = [];
    let status = '';
    let pathKey = '';

    function render(points) {
        for (const [id, item] of markers) {
            if (!points.some(p => p.id === id)) {
                item.pin.remove();
                item.button.remove();
                markers.delete(id);
            }
        }
        if (!points.length) {
            if (controls.textContent !== status) controls.textContent = status;
        } else {
            if (!markers.size) controls.replaceChildren();
            for (const p of points) {
                if (!markers.has(p.id)) {
                    const node = document.createElement('div');
                    node.className = p.estimated ? 'vehicle-marker estimated-rail' : 'vehicle-marker';
                    node.textContent = p.code || (p.mode === 'Buss' ? 'B' : 'T');
                    node.setAttribute('aria-hidden', 'true');
                    const pin = new lib.Marker({element: node, opacityWhenCovered: 1}).setLngLat(p.point).addTo(map);
                    const button = document.createElement('button');
                    button.type = 'button';
                    button.dataset.trip = p.id;
                    button.setAttribute('aria-pressed', 'false');
                    button.onclick = () => locate(current, p.id);
                    node.onclick = event => {
                        event.stopPropagation();
                        if (p.athens) {
                            host.visit('#athens/tur/' + encodeURIComponent(p.liveId || p.id));
                        } else if (!onRun && p.mode === 'Buss') {
                            host.visit('#buss/' + p.date + '/' + encodeURIComponent(p.id) + '/');
                        } else {
                            button.click();
                        }
                    };
                    const mode = document.createElement('span');
                    mode.textContent = p.estimated ? text('Estimert ', 'Makadirio ', 'Estimate ') : modeName(p.mode) + ' ';
                    const label = document.createElement('span');
                    button.append(mode, label);
                    controls.append(button);
                    markers.set(p.id, {pin, button, label, updated: p.updated});
                }
                const item = markers.get(p.id);
                const {pin, button, label} = item;
                if (item.updated !== p.updated) {
                    pin.setLngLat(p.point);
                    item.updated = p.updated;
                }
                const seconds = Math.max(0, Math.floor((Date.now() - p.updated) / 1000));
                label.textContent = (p.code || '–') + ' · ' + seconds + ' s';
                const mode = modeName(p.mode).toLowerCase();
                button.title = text(
                    `Følg ${mode} ${p.code} · posisjon for ${seconds} sekund sidan`,
                    `Fuatilia ${mode} ${p.code} · eneo la sekunde ${seconds} zilizopita`,
                    `Fuata ${mode} ${p.code} · location ya sekunde ${seconds} zilizopita`
                );
                if (p.estimated) {
                    label.textContent = p.code;
                    button.title = text(
                        `Estimert posisjon for ${p.code} frå rutetabellen`,
                        `Makadirio ya eneo la ${p.code} kulingana na ratiba`,
                        `Estimate ya location ya ${p.code} kutoka kwa timetable`
                    );
                }
                button.setAttribute('aria-label', button.title);
                pin.getElement().title = !onRun && p.mode === 'Buss'
                    ? text('Sjå heile turen til buss ', 'Angalia safari nzima ya basi ', 'Cheki trip yote ya bus ') + p.code : button.title;
            }
        }
        const changed = points.length !== current.length || points.some((p, i) =>
            p.id !== current[i]?.id || p.updated !== current[i]?.updated);
        current = points;
        if (changed) locate(points);
    }

    async function poll(trips) {
        request = new AbortController();
        const deadline = setTimeout(() => request.abort(), 6500);
        try {
            const athens = [...trips.values()].every(t => t.athens);
            const result = await fetch(athens ? '/api/athens/vehicles' : '/api/vehicles', {
                method: 'POST', signal: request.signal, cache: 'no-store',
                headers: {'Content-Type': 'application/json'},
                body: JSON.stringify([...trips.values()].map(({id, date, line}) => athens ? {id, line} : {id, date}))
            });
            if (!result.ok) throw new Error('No position response');
            const response = await result.json();
            if (!Array.isArray(response)) throw new Error('Invalid position response');
            reports = response;
            status = text('Ingen sanntidsposisjon', 'Hakuna eneo la moja kwa moja', 'Hakuna live location');
        } catch {
            status = text('Posisjon utilgjengeleg', 'Eneo halipatikani', 'Location haipatikani');
        } finally {
            clearTimeout(deadline);
            request = null;
        }
        if (!signal.aborted) tick();
    }

    function tick() {
        const now = Date.now();
        const trips = upcoming(JSON.parse(host.dataset.services), now);
        const paths = [...trips.values()]
            .filter(t => (t.arrival ?? t.start) > now && t.approach?.length)
            .flatMap(t => t.approach);
        const key = paths.join('|');
        if (key !== pathKey) {
            pathKey = key;
            showApproach(paths);
        }
        if (!trips.size) {
            status = '';
            reports = [];
        } else if (host.visible && !document.hidden && !request && now >= nextCheck) {
            nextCheck = now + ([...trips.values()].some(t => t.athens) ? 15000 : refresh);
            poll(trips);
        }
        if (!document.hidden) render(freshPositions(trips, reports, now));
    }

    tick();
    const timer = setInterval(tick, 1000);
    document.addEventListener('visibilitychange', tick, {signal});
    signal.addEventListener('abort', () => {
        clearInterval(timer);
        request?.abort();
        markers.forEach(({pin}) => pin.remove());
    }, {once: true});
}
