// Only used when opening the place lookup. The normal path never prompts.
// Round in the browser before the hint can reach a network request.
export async function placeFocus(ask = false, nav = globalThis.navigator) {
    try {
        if (!nav?.geolocation) return null;
        if (!ask && (await nav.permissions?.query({name:'geolocation'}))?.state !== 'granted') return null;
        return await new Promise(resolve => {
            const timeout = ask ? 7500 : 900;
            const timer = setTimeout(() => resolve(null), timeout + 100);
            const finish = p => { clearTimeout(timer); resolve(p); };
            nav.geolocation.getCurrentPosition(({coords, timestamp}) => {
                const {latitude, longitude, accuracy} = coords;
                if (![timestamp, latitude, longitude, accuracy].every(Number.isFinite) ||
                    Date.now() - timestamp > 300000 || accuracy > 5000 || accuracy <= 0) return finish(null);
                const round = n => Math.round(n * 20) / 20;
                finish({latitude:round(latitude), longitude:round(longitude)});
            }, () => finish(null), {enableHighAccuracy:false, maximumAge:300000, timeout});
        });
    } catch { return null; }
}

// This is a single reading for an explicit departure search. It neither
// starts the live map watch nor depends on the map, WebGL or a fast link.
export function readOrigin(geo = globalThis.navigator?.geolocation) {
    return new Promise((resolve, reject) => {
        const sw = globalThis.document?.documentElement?.lang?.split('-')[0] === 'sw';
        if (!geo) return reject(sw ? 'Kivinjari hiki hakiwezi kupata mahali ulipo. Chagua kituo.' :
            'Denne nettlesaren kan ikkje finne posisjonen. Vel eit stopp.');
        geo.getCurrentPosition(({coords, timestamp}) => {
            const {latitude, longitude, accuracy} = coords;
            if (![latitude, longitude, accuracy, timestamp].every(Number.isFinite) ||
                accuracy <= 0 || accuracy > 250 || Date.now() - timestamp > 30000) {
                reject(sw ? 'Usahihi wa eneo hautoshi. Jaribu tena au chagua kituo.' :
                    'Posisjonen er for usikker. Prøv igjen eller vel eit stopp.');
                return;
            }
            resolve({
                latitude: Number(latitude.toFixed(5)),
                longitude: Number(longitude.toFixed(5)),
                accuracy: Math.ceil(accuracy)
            });
        }, e => {
            if (e.code === 1) {
                reject(sw ? 'Ruhusu Kyss kupata mahali ulipo katika kivinjari au chagua kituo.' :
                    'Kyss har ikkje tilgang til posisjonen din. Tillat posisjon i nettlesaren eller vel eit stopp.');
            } else {
                reject(sw ? 'Mahali ulipo hapakupatikana. Jaribu tena au chagua kituo.' :
                    'Fann ikkje posisjonen din. Prøv igjen eller vel eit stopp.');
            }
        },
        {enableHighAccuracy:true, maximumAge:5000, timeout:12000});
    });
}
