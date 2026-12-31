// Map modules load on demand, after Kyss has set the document language.
export function text(nn, sw) {
    return globalThis.document?.documentElement?.lang === 'sw' ? sw : nn;
}

// Mode names are also used for navigation. Translate only the visible label.
export function modeName(mode) {
    return text(mode, {Buss:'Basi', Bane:'Tramu', Trikk:'Tramu'}[mode] ?? mode);
}
