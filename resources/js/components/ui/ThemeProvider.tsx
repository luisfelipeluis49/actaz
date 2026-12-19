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

function initialPreference(): ThemePreference {
    return typeof window === 'undefined' ? 'system' : readThemePreference();
}

function initialSystemDark(): boolean {
    return typeof window === 'undefined' ? false : systemPrefersDark();
}

/**
 * Owns the theme for the app shell: reads the stored preference, follows the OS while it is
 * `system`, writes `data-theme` on <html>, and removes it on unmount (back to the public site).
 * Wrap the app shell once, inside an element with `data-ui-app`.
 */
export function ThemeProvider({ children }: { children: ReactNode }) {
    const [preference, setPreferenceState] = useState<ThemePreference>(initialPreference);
    const [systemDark, setSystemDark] = useState<boolean>(initialSystemDark);
    const resolvedTheme = resolveTheme(preference, systemDark);

    useEffect(() => watchSystemTheme(setSystemDark), []);
    useEffect(() => applyTheme(document.documentElement, preference, resolvedTheme), [preference, resolvedTheme]);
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
