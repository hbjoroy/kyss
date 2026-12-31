// Map modules load on demand, after Kyss has set the document language.
export function text(nn, sw, kenya = sw) {
    const lang = globalThis.document?.documentElement?.lang;
    if (lang === 'sw-KE') return kenya;
    return lang?.split('-')[0] === 'sw' ? sw : nn;
}

// Mode names are also used for navigation. Translate only the visible label.
export function modeName(mode) {
    if (mode === 'Buss') return text(mode, 'Basi');
    if (mode === 'Bane' || mode === 'Trikk') return text(mode, 'Tramu');
    return mode;
}
