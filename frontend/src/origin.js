// This is a single reading for an explicit departure search. It neither
// starts the live map watch nor depends on the map, WebGL or a fast link.
export function readOrigin(geo = globalThis.navigator?.geolocation) {
    return new Promise((resolve, reject) => {
        if (!geo) return reject('Denne nettlesaren kan ikkje finne posisjonen. Vel eit stopp.');
        geo.getCurrentPosition(({coords, timestamp}) => {
            const {latitude, longitude, accuracy} = coords;
            if (![latitude, longitude, accuracy, timestamp].every(Number.isFinite) ||
                accuracy <= 0 || accuracy > 250 || Date.now() - timestamp > 30000) {
                reject('Posisjonen er for usikker. Prøv igjen eller vel eit stopp.');
                return;
            }
            resolve({
                latitude: Number(latitude.toFixed(5)),
                longitude: Number(longitude.toFixed(5)),
                accuracy: Math.ceil(accuracy)
            });
        }, e => reject(e.code === 1 ?
            'Kyss har ikkje tilgang til posisjonen din. Tillat posisjon i nettlesaren eller vel eit stopp.' :
            'Fann ikkje posisjonen din. Prøv igjen eller vel eit stopp.'),
        {enableHighAccuracy:true, maximumAge:5000, timeout:12000});
    });
}
