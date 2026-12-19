/**
 * Decides how a glass surface is drawn, from the user's accessibility preferences and what the
 * browser can do. Pure: every input is injected, so tests can cover each media query even where
 * the DOM implementation does not emulate it. The CSS in resources/css/app.css applies the same
 * fallbacks with media queries, so the result is right before hydration too.
 */

export type GlassLevel = 'none' | 'frosted' | 'clear';

/**
 * - `webgl`: CSS backdrop blur plus the shared WebGL2 lighting layer (rim, top reflection, specular, edge shade).
 * - `css`: CSS backdrop-filter only (no WebGL2, the budget is spent, or WebGL is turned off).
 * - `solid`: an opaque surface (reduced transparency, no backdrop-filter, or level `none`).
 * - `solid-contrast`: an opaque surface with a strong border (more contrast, forced colors).
 */
export type GlassMode = 'webgl' | 'css' | 'solid' | 'solid-contrast';

export type GlassEnvironment = {
    reducedTransparency: boolean;
    moreContrast: boolean;
    forcedColors: boolean;
    reducedMotion: boolean;
    webgl2: boolean;
    backdropFilter: boolean;
    /** The app turned the WebGL2 layer off (setting, low-power device, debugging). */
    webglDisabled?: boolean;
};

export type GlassCapability = {
    mode: GlassMode;
    /** Whether the optics layer may animate (pointer light). Never under reduced motion. */
    animate: boolean;
    reason: string;
};

export const GLASS_MEDIA_QUERIES = {
    reducedTransparency: '(prefers-reduced-transparency: reduce)',
    moreContrast: '(prefers-contrast: more)',
    forcedColors: '(forced-colors: active)',
    reducedMotion: '(prefers-reduced-motion: reduce)',
} as const;

/** What the server and the first client render assume: plain CSS glass, no animation. */
export const SSR_GLASS_ENVIRONMENT: GlassEnvironment = {
    reducedTransparency: false,
    moreContrast: false,
    forcedColors: false,
    reducedMotion: true,
    webgl2: false,
    backdropFilter: true,
};

function solidReason(level: GlassLevel, env: GlassEnvironment): GlassCapability | null {
    if (env.forcedColors) return { mode: 'solid-contrast', animate: false, reason: 'forced-colors' };
    if (env.moreContrast) return { mode: 'solid-contrast', animate: false, reason: 'prefers-contrast' };
    if (level === 'none') return { mode: 'solid', animate: false, reason: 'level-none' };
    if (env.reducedTransparency) return { mode: 'solid', animate: false, reason: 'reduced-transparency' };
    if (!env.backdropFilter) return { mode: 'solid', animate: false, reason: 'no-backdrop-filter' };
    return null;
}

export function resolveGlassMode(level: GlassLevel, env: GlassEnvironment): GlassCapability {
    const solid = solidReason(level, env);
    if (solid) return solid;
    if (env.webglDisabled) return { mode: 'css', animate: false, reason: 'webgl-disabled' };
    if (!env.webgl2) return { mode: 'css', animate: false, reason: 'no-webgl2' };
    return { mode: 'webgl', animate: !env.reducedMotion, reason: 'webgl2' };
}

type MediaWindow = Pick<Window, 'matchMedia'> & { CSS?: { supports(property: string, value: string): boolean } };

export function supportsBackdropFilter(css: MediaWindow['CSS'] | undefined): boolean {
    if (!css || typeof css.supports !== 'function') return false;
    return css.supports('backdrop-filter', 'blur(1px)') || css.supports('-webkit-backdrop-filter', 'blur(1px)');
}

function matches(win: MediaWindow, query: string): boolean {
    return typeof win.matchMedia === 'function' ? win.matchMedia(query).matches : false;
}

/** Reads the live environment. `webgl2` comes from the probe (lib/liquid-glass/manager.ts). */
export function readGlassEnvironment(win: MediaWindow, webgl2: boolean, webglDisabled = false): GlassEnvironment {
    return {
        reducedTransparency: matches(win, GLASS_MEDIA_QUERIES.reducedTransparency),
        moreContrast: matches(win, GLASS_MEDIA_QUERIES.moreContrast),
        forcedColors: matches(win, GLASS_MEDIA_QUERIES.forcedColors),
        reducedMotion: matches(win, GLASS_MEDIA_QUERIES.reducedMotion),
        webgl2,
        backdropFilter: supportsBackdropFilter(win.CSS),
        webglDisabled,
    };
}

/** Calls `onChange` when any of the glass media queries flips; returns the unsubscribe function. */
export function watchGlassEnvironment(win: MediaWindow, onChange: () => void): () => void {
    if (typeof win.matchMedia !== 'function') return () => undefined;
    const lists = Object.values(GLASS_MEDIA_QUERIES).map((query) => win.matchMedia(query));
    lists.forEach((list) => list.addEventListener?.('change', onChange));
    return () => lists.forEach((list) => list.removeEventListener?.('change', onChange));
}
