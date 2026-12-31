import {text} from './map-language.js';

// A TfL prediction is not a GPS fix. Keep it off the reported-position path.
export function candidate(ride, rows) {
    const matches = rows.filter(row => row.line === ride.line && row.stop === ride.from &&
        Math.abs(Date.parse(row.expected) - ride.start) <= 90_000);
    return matches.length === 1 ? matches[0].vehicle : null;
}

export function serves(ride, vehicle, rows) {
    const board = rows.findIndex(row => row.stop === ride.from && row.vehicle === vehicle &&
        row.line === ride.line && Math.abs(Date.parse(row.expected) - ride.start) <= 90_000);
    return board >= 0 && rows.slice(board + 1).some(row =>
        row.stop === ride.to && row.vehicle === vehicle && row.line === ride.line);
}

// Interpolate by cumulative distance along the road. Never cut across the
// bend or continue past the next predicted stop without another update.
export function pointAt(path, estimate, now, floor=0) {
    if (!estimate || !(estimate.generated_ms <= now + 5000 && now < estimate.expires_ms &&
        estimate.expires_ms <= estimate.generated_ms + 90000 && estimate.travel_ms > 0)) return null;
    const lengths = path.slice(1).map(([x,y],i) =>
        Math.hypot((x-path[i][0]) * 0.623, y-path[i][1]));
    const fraction = Math.max(floor, Math.min(1, 1-(estimate.arrival_ms-now)/estimate.travel_ms));
    let left = fraction * lengths.reduce((sum,n) => sum+n,0);
    for (const [i,len] of lengths.entries()) {
        if (len > 0 && left <= len) {
            return path[i].map((v,k) => v+(path[i+1][k]-v)*left/len);
        }
        left -= len;
    }
    return path.at(-1);
}

export function trackEstimate(host, map, lib, signal, decode, locate, display, rides) {
    const standalone = host.hasAttribute('data-estimate');
    let request, active, prediction, path, pin, button, last, lastKey;
    // A delayed bus can pause, but a revised ETA alone must not make it
    // reverse along the same street.
    let progress = 0;
    let segment = '';
    let pending = false;
    let nextCheck = 0;
    const controls = document.createElement('div');
    controls.className = 'vehicle-controls forecast-controls';
    host.append(controls);

    function clear() {
        if (!pin) return;
        pin.remove();
        pin = null;
        controls.replaceChildren();
        last = null;
        lastKey = null;
        segment = '';
        display(null, []);
        locate([]);
    }

    async function get(endpoint,id) {
        const response = await fetch('/api/london/' + endpoint + '?id=' + encodeURIComponent(id) +
            (endpoint === 'vehicle' ? '&map=true' : ''), {signal: request.signal, cache:'no-store'});
        if (!response.ok) throw new Error('TfL');
        return response.json();
    }

    async function refresh(ride) {
        pending = true;
        request = new AbortController();
        const timer = setTimeout(() => request.abort(), 12000);
        try {
            // Bind to a unique vehicle only after checking both stops in order.
            // Keep that exact vehicle/trip key even after it passes the origin.
            const locked = active?.id === ride.id;
            const vehicle = locked ? active.vehicle :
                candidate(ride,(await get('stop',ride.from)).arrivals);
            if (!vehicle || signal.aborted) return;
            const board = await get('vehicle',vehicle);
            if (signal.aborted || (!locked && !serves(ride,vehicle,board.arrivals))) return;
            active = {...ride,vehicle};
            prediction = board.estimate;
        } catch { /* An old prediction still has its original expiry. */ }
        finally {
            clearTimeout(timer);
            pending = false;
            if (!signal.aborted) draw();
        }
    }

    function draw() {
        if (signal.aborted || document.hidden) return;
        const now = Date.now();
        if (standalone) {
            prediction = JSON.parse(host.dataset.estimate || 'null');
            active = {id:'selected',code:host.dataset.code};
        }
        if (!active || !prediction || now >= active.end || !prediction.sections?.length) return clear();
        const key = active.id + ':' + prediction.generated_ms + ':' + prediction.arrival_ms;
        if (key !== lastKey) path = decode(prediction.sections[0].path);
        const interval = active.id + ':' + prediction.sections[0].path;
        if (interval !== segment) {
            segment = interval;
            progress = 0;
        }
        const point = pointAt(path,prediction,now,progress);
        if (!point) return clear();
        progress = Math.max(progress,Math.min(1,1-(prediction.arrival_ms-now)/prediction.travel_ms));
        const label = text('Om lag · ', 'Takriban · ', 'Estimate · ') + active.code;
        const tip = text('Estimert frå TfL · ', 'Makadirio ya TfL · ', 'Estimate ya TfL · ') + prediction.previous + ' → ' + prediction.next;
        if (!pin) {
            const node = document.createElement('div');
            node.className = 'vehicle-marker forecast-marker';
            node.setAttribute('aria-hidden','true');
            pin = new lib.Marker({element:node,opacityWhenCovered:1}).setLngLat(point).addTo(map);
            button = document.createElement('button');
            button.type = 'button';
            button.setAttribute('aria-pressed','false');
            button.onclick = () => {if (last) locate([last],last.id);};
            node.onclick = e => {
                e.stopPropagation();
                if (standalone) button.click();
                else host.visit('#london/tur/' + encodeURIComponent(active.vehicle));
            };
            controls.append(button);
        }
        if (key !== lastKey) {
            const to = prediction.sections.findIndex(s => s.to === active.from);
            const approach = to < 0 ? [] : prediction.sections.slice(0,to+1).map(s=>s.path);
            display(prediction, approach);
            pin.getElement().textContent = '≈ ' + active.code;
            pin.getElement().title = tip;
            pin.getElement().setAttribute('aria-label',tip);
            button.dataset.trip = active.id;
            button.textContent = label;
            button.title = tip;
            button.setAttribute('aria-label', text('Følg buss ', 'Fuatilia basi ', 'Fuata bus ') + active.code + '. ' + tip);
            lastKey = key;
        }
        last = {id:active.id, point, estimated:true};
        pin.setLngLat(point);
        locate([last]);
    }

    function tick() {
        const now = Date.now();
        if (!standalone && host.visible && !document.hidden && !pending && now >= nextCheck) {
            const ride = rides.find(r => r.start <= now + 600000 && r.end > now &&
                (r.start > now - 90000 || active?.id === r.id));
            if (ride) {
                nextCheck = now + 20000;
                refresh(ride);
            }
        }
        draw();
    }
    tick();
    const timer = setInterval(tick,2500);
    document.addEventListener('visibilitychange', tick, {signal});
    signal.addEventListener('abort', () => {
        clearInterval(timer);
        request?.abort();
        pin?.remove();
    },{once:true});
}
