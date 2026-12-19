import { useState } from 'react';

import {
    evaluateCustomContrast,
    type FontPairPreset,
    type PalettePreset,
    type SiteTheme,
    type ThemeColors,
} from '../../site/siteTheme';

/** Editable custom colors (used when the palette is "custom"). */
export type CustomColors = { primary: string; accent: string; surface: string; text: string };

function customPreview(base: ThemeColors, custom: CustomColors): ThemeColors {
    return {
        ...base,
        primary: custom.primary,
        primary_deep: custom.primary,
        accent: custom.accent,
        accent_on_primary: custom.accent,
        surface: custom.surface,
        text: custom.text,
        text_strong: custom.text,
    };
}

const pickCustom = ({ primary, accent, surface, text }: ThemeColors): CustomColors => ({
    primary,
    accent,
    surface,
    text,
});

/** Draft site theme: palette, custom colors and font pair, with the live preview theme and contrast checks. */
export function useThemeDraft(theme: SiteTheme, palettePresets: PalettePreset[], fontPairPresets: FontPairPreset[]) {
    const [paletteKey, setPaletteKey] = useState(theme.palette_key);
    const [fontPairKey, setFontPairKey] = useState(theme.font_pair_key);
    const [custom, setCustom] = useState<CustomColors>(() => pickCustom(theme.colors));
    const activePreset = palettePresets.find((p) => p.key === paletteKey);
    const activeFont = fontPairPresets.find((f) => f.key === fontPairKey) ?? fontPairPresets[0];
    const colors = activePreset ? activePreset.colors : customPreview(theme.colors, custom);
    const preview: SiteTheme = {
        ...theme,
        palette_key: paletteKey,
        colors,
        font_pair_key: fontPairKey,
        font_display: activeFont?.display ?? theme.font_display,
        font_body: activeFont?.body ?? theme.font_body,
    };
    const contrast = evaluateCustomContrast(colors.primary, colors.accent, colors.surface, colors.text);
    const isCustom = paletteKey === 'custom';
    const changePalette = (nextKey: string) => {
        setPaletteKey(nextKey);
        const preset = palettePresets.find((p) => p.key === nextKey);
        if (preset) setCustom(pickCustom(preset.colors));
    };
    const setColor = (key: keyof CustomColors, value: string) => setCustom((prev) => ({ ...prev, [key]: value }));
    return {
        paletteKey,
        fontPairKey,
        setFontPairKey,
        custom,
        setColor,
        changePalette,
        preview,
        contrast,
        isCustom,
        blocked: isCustom && !contrast.passes,
    };
}

export type ThemeDraft = ReturnType<typeof useThemeDraft>;
