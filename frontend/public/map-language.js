// Map modules load on demand, after Kyss has set the document language.
export function text(nn, sw, sheng = sw) {
    const lang = globalThis.document?.documentElement?.lang;
    if (lang === 'sw-KE-x-sheng') return sheng;
    return lang?.split('-')[0] === 'sw' ? sw : nn;
}

// Mode names are also used for navigation. Translate only the visible label.
export function modeName(mode) {
    if (mode === 'Buss') return text(mode, 'Basi', 'Bus');
    if (mode === 'Bane' || mode === 'Trikk') return text(mode, 'Tramu', 'Tram');
    return mode;
}
