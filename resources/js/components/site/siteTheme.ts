import type { CSSProperties } from 'react';

export interface ThemeColors {
    primary: string;
    primary_deep: string;
    accent: string;
    accent_on_primary: string;
    surface: string;
    text: string;
    text_strong: string;
    field: string;
    muted: string;
}

export interface SiteTheme {
    palette_key: string;
    colors: ThemeColors;
    font_pair_key: string;
    font_display: string;
    font_body: string;
    logo_url: string | null;
    logo_width: number | null;
    logo_height: number | null;
    favicon_url: string | null;
    revision: number;
    updated_on: string | null;
}

export interface PalettePreset {
    key: string;
    label: string;
    colors: ThemeColors;
}

export interface FontPairPreset {
    key: string;
    label: string;
    display: string;
    body: string;
}

/**
 * Shared CSS custom property mapping for SiteLayout, WebsiteChatbot, and future client portal (#62).
 * Only emits validated server-provided theme tokens.
 */
export function siteThemeVars(theme?: SiteTheme | null): CSSProperties | undefined {
    if (!theme) {
        return undefined;
    }

    return {
        '--color-navy': theme.colors.primary,
        '--color-navy-deep': theme.colors.primary_deep,
        '--color-sand': theme.colors.surface,
        '--color-gold': theme.colors.accent,
        '--color-gold-on-navy': theme.colors.accent_on_primary,
        '--color-ink': theme.colors.text,
        '--color-ink-strong': theme.colors.text_strong,
        '--color-field': theme.colors.field,
        '--color-muted': theme.colors.muted,
        '--font-display': theme.font_display,
        '--font-body': theme.font_body,
    } as CSSProperties;
}

export function parseHexRgb(hex: string): [number, number, number] | null {
    const normalized = hex.trim();
    if (!/^#[0-9a-fA-F]{6}$/.test(normalized)) {
        return null;
    }
    const r = Number.parseInt(normalized.slice(1, 3), 16);
    const g = Number.parseInt(normalized.slice(3, 5), 16);
    const b = Number.parseInt(normalized.slice(5, 7), 16);
    return [r, g, b];
}

function channelLuminance(c: number): number {
    const srgb = c / 255;
    return srgb <= 0.04045 ? srgb / 12.92 : ((srgb + 0.055) / 1.055) ** 2.4;
}

export function contrastRatio(hexA: string, hexB: string): number | null {
    const a = parseHexRgb(hexA);
    const b = parseHexRgb(hexB);
    if (!a || !b) {
        return null;
    }
    const la = 0.2126 * channelLuminance(a[0]) + 0.7152 * channelLuminance(a[1]) + 0.0722 * channelLuminance(a[2]);
    const lb = 0.2126 * channelLuminance(b[0]) + 0.7152 * channelLuminance(b[1]) + 0.0722 * channelLuminance(b[2]);
    const lighter = Math.max(la, lb);
    const darker = Math.min(la, lb);
    return (lighter + 0.05) / (darker + 0.05);
}

export interface ContrastCheckResult {
    textOnSurface: number | null;
    whiteOnPrimary: number | null;
    accentOnSurface: number | null;
    textStrongOnAccent: number | null;
    passes: boolean;
}

function darkenHex(hex: string, factor: number): string | null {
    const rgb = parseHexRgb(hex);
    if (!rgb) {
        return null;
    }
    const ch = (v: number) =>
        Math.min(255, Math.max(0, Math.round(v * factor)))
            .toString(16)
            .padStart(2, '0');
    return `#${ch(rgb[0])}${ch(rgb[1])}${ch(rgb[2])}`;
}

export function evaluateCustomContrast(
    primary: string,
    accent: string,
    surface: string,
    text: string,
): ContrastCheckResult {
    const textOnSurface = contrastRatio(text, surface);
    const whiteOnPrimary = contrastRatio('#ffffff', primary);
    const accentOnSurface = contrastRatio(accent, surface);
    const textStrong = darkenHex(text, 0.5);
    const textStrongOnAccent = textStrong ? contrastRatio(textStrong, accent) : null;
    const passes =
        textOnSurface !== null &&
        textOnSurface >= 4.5 &&
        whiteOnPrimary !== null &&
        whiteOnPrimary >= 4.5 &&
        accentOnSurface !== null &&
        accentOnSurface >= 3.0 &&
        textStrongOnAccent !== null &&
        textStrongOnAccent >= 4.5;
    return { textOnSurface, whiteOnPrimary, accentOnSurface, textStrongOnAccent, passes };
}
