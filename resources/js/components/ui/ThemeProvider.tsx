import { createContext, type ReactNode, useCallback, useContext, useEffect, useMemo, useState } from 'react';

import {
    applyTheme,
    clearTheme,
    readThemePreference,
    type ResolvedTheme,
    resolveTheme,
    systemPrefersDark,
    type ThemePreference,
    watchSystemTheme,
    writeThemePreference,
} from '../../lib/theme';

type ThemeContextValue = {
    preference: ThemePreference;
    resolvedTheme: ResolvedTheme;
    setPreference: (preference: ThemePreference) => void;
};

const ThemeContext = createContext<ThemeContextValue | null>(null);

/**
 * Owns the theme for the app shell: reads the stored preference after hydration (so SSR and the
 * first client render match), follows the OS while it is `system`, writes `data-theme` on <html>,
 * and removes it on unmount (back to the public site). Wrap the app shell once, inside `[data-ui-app]`.
 */
export function ThemeProvider({ children }: { children: ReactNode }) {
    const [preference, setPreferenceState] = useState<ThemePreference>('system');
    const [systemDark, setSystemDark] = useState<boolean>(false);
    const [hydrated, setHydrated] = useState(false);
    const resolvedTheme = resolveTheme(preference, systemDark);

    useEffect(() => {
        setPreferenceState(readThemePreference());
        setSystemDark(systemPrefersDark());
        setHydrated(true);
        return watchSystemTheme(setSystemDark);
    }, []);
    useEffect(() => {
        if (hydrated) applyTheme(document.documentElement, preference, resolvedTheme);
    }, [hydrated, preference, resolvedTheme]);
    useEffect(() => () => clearTheme(document.documentElement), []);

    const setPreference = useCallback((next: ThemePreference) => {
        writeThemePreference(next);
        setPreferenceState(next);
    }, []);

    const value = useMemo(
        () => ({ preference, resolvedTheme, setPreference }),
        [preference, resolvedTheme, setPreference],
    );
    return <ThemeContext.Provider value={value}>{children}</ThemeContext.Provider>;
}

export function useTheme(): ThemeContextValue {
    const value = useContext(ThemeContext);
    if (!value) throw new Error('useTheme must be used inside <ThemeProvider>.');
    return value;
}
