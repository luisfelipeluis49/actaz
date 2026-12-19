/**
 * Theme preference (light | dark | system) for the app shell.
 *
 * The inline script in resources/views/app.html applies the same rules before first paint,
 * with the same storage key and attributes; tests/ui-theme.test.mjs keeps the two in step.
 * Every browser API is injected or guarded, so this module is safe during SSR.
 */

export type ThemePreference = 'light' | 'dark' | 'system';
export type ResolvedTheme = 'light' | 'dark';

export const THEME_STORAGE_KEY = 'actaz:theme';
export const THEME_ATTRIBUTE = 'data-theme';
export const THEME_PREFERENCE_ATTRIBUTE = 'data-theme-preference';
export const DARK_SCHEME_QUERY = '(prefers-color-scheme: dark)';
export const THEME_PREFERENCES: readonly ThemePreference[] = ['light', 'dark', 'system'];

type ReadableStorage = Pick<Storage, 'getItem'>;
type WritableStorage = Pick<Storage, 'setItem' | 'removeItem'>;
type MatchMedia = (query: string) => Pick<MediaQueryList, 'matches' | 'addEventListener' | 'removeEventListener'>;

export function isThemePreference(value: unknown): value is ThemePreference {
    return value === 'light' || value === 'dark' || value === 'system';
}

function defaultStorage(): Storage | null {
    try {
        return typeof window === 'undefined' ? null : window.localStorage;
    } catch {
        return null;
    }
}

function defaultMatchMedia(): MatchMedia | null {
    return typeof window === 'undefined' || typeof window.matchMedia !== 'function'
        ? null
        : window.matchMedia.bind(window);
}

/** The stored preference; `system` when nothing (or something invalid) is stored or storage is blocked. */
export function readThemePreference(storage: ReadableStorage | null = defaultStorage()): ThemePreference {
    try {
        const stored = storage?.getItem(THEME_STORAGE_KEY);
        return stored === 'light' || stored === 'dark' ? stored : 'system';
    } catch {
        return 'system';
    }
}

/** Persists an explicit choice; `system` removes the key so the OS preference rules again. */
export function writeThemePreference(
    preference: ThemePreference,
    storage: WritableStorage | null = defaultStorage(),
): void {
    try {
        if (preference === 'system') storage?.removeItem(THEME_STORAGE_KEY);
        else storage?.setItem(THEME_STORAGE_KEY, preference);
    } catch {
        // Private mode or a full quota: the choice still applies for this page view.
    }
}

export function systemPrefersDark(matchMedia: MatchMedia | null = defaultMatchMedia()): boolean {
    return matchMedia?.(DARK_SCHEME_QUERY).matches ?? false;
}

export function resolveTheme(preference: ThemePreference, systemDark: boolean): ResolvedTheme {
    if (preference === 'system') return systemDark ? 'dark' : 'light';
    return preference;
}

/** Writes the resolved theme and the preference on the root element (`<html>`). */
export function applyTheme(root: Element, preference: ThemePreference, resolved: ResolvedTheme): void {
    root.setAttribute(THEME_ATTRIBUTE, resolved);
    root.setAttribute(THEME_PREFERENCE_ATTRIBUTE, preference);
}

/** Removes the theme attributes, e.g. when navigating from the app back to the public site. */
export function clearTheme(root: Element): void {
    root.removeAttribute(THEME_ATTRIBUTE);
    root.removeAttribute(THEME_PREFERENCE_ATTRIBUTE);
}

/** Calls `onChange` whenever the OS color scheme changes; returns the unsubscribe function. */
export function watchSystemTheme(
    onChange: (systemDark: boolean) => void,
    matchMedia: MatchMedia | null = defaultMatchMedia(),
): () => void {
    const query = matchMedia?.(DARK_SCHEME_QUERY);
    if (!query) return () => undefined;
    const listener = (event: { matches: boolean }) => onChange(event.matches);
    query.addEventListener('change', listener);
    return () => query.removeEventListener('change', listener);
}

export const THEME_LABELS: Record<ThemePreference, string> = {
    light: 'Claro',
    dark: 'Escuro',
    system: 'Sistema',
};
