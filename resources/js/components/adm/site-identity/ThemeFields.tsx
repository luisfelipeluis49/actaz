import { siteIdentityText as text } from '../../../i18n/siteIdentity';
import { type FontPairPreset, type PalettePreset, type SiteTheme, siteThemeVars } from '../../site/siteTheme';
import { Input, Select } from '../../ui';
import { labelClass } from '../AdmUi';
import { FieldError } from './fields';
import type { CustomColors, ThemeDraft } from './useThemeDraft';

const t = text.siteThemeSettings;
type Errors = Record<string, string | undefined>;

function ColorHexField({
    name,
    label,
    value,
    onChange,
    error,
}: {
    name: string;
    label: string;
    value: string;
    onChange: (value: string) => void;
    error?: string;
}) {
    return (
        <div className="space-y-1">
            <label className={`block ${labelClass}`} htmlFor={name}>
                {label}
            </label>
            <div className="flex items-center gap-2">
                <input
                    type="color"
                    aria-label={label}
                    value={/^#[0-9a-fA-F]{6}$/.test(value) ? value : '#000000'}
                    onChange={(e) => onChange(e.target.value)}
                    className="ax-focus-ring h-9 w-11 shrink-0 cursor-pointer rounded-control border border-border-strong bg-surface"
                />
                <Input
                    id={name}
                    name={name}
                    type="text"
                    maxLength={7}
                    value={value}
                    onChange={(e) => onChange(e.target.value)}
                />
            </div>
            <FieldError name={name}>{error}</FieldError>
        </div>
    );
}

const COLOR_FIELDS: { key: keyof CustomColors; name: string; label: string }[] = [
    { key: 'primary', name: 'primary_color', label: t.primaryColorLabel },
    { key: 'accent', name: 'accent_color', label: t.accentColorLabel },
    { key: 'surface', name: 'surface_color', label: t.surfaceColorLabel },
    { key: 'text', name: 'text_color', label: t.textColorLabel },
];

export function CustomColorFields({ draft, errors }: { draft: ThemeDraft; errors: Errors }) {
    return (
        <div className="grid gap-4 sm:grid-cols-2">
            {COLOR_FIELDS.map(({ key, name, label }) => (
                <ColorHexField
                    key={name}
                    name={name}
                    label={label}
                    value={draft.custom[key]}
                    onChange={(value) => draft.setColor(key, value)}
                    error={errors[name]}
                />
            ))}
        </div>
    );
}

function ContrastRow({ label, ratio, min }: { label: string; ratio: number | null; min: number }) {
    const passes = ratio !== null && ratio >= min;
    return (
        <li className="flex items-center justify-between gap-2">
            <span>{label}</span>
            <span className={passes ? 'font-medium text-success' : 'font-medium text-danger'}>
                {ratio !== null ? `${ratio.toFixed(2)}:1` : '—'} ({passes ? t.contrastPass : 'WCAG AA'})
            </span>
        </li>
    );
}

export function ContrastPanel({ draft }: { draft: ThemeDraft }) {
    const c = draft.contrast;
    return (
        <div className="rounded-control border border-border bg-surface-subtle p-3 text-sm text-foreground">
            <p className="font-medium">{t.contrastTitle}</p>
            <ul className="mt-2 space-y-1">
                <ContrastRow label={t.contrastTextSurface} ratio={c.textOnSurface} min={4.5} />
                <ContrastRow label={t.contrastTextPrimary} ratio={c.whiteOnPrimary} min={4.5} />
                <ContrastRow label={t.contrastAccentSurface} ratio={c.accentOnSurface} min={3.0} />
                <ContrastRow label={t.contrastTextAccent} ratio={c.textStrongOnAccent} min={4.5} />
            </ul>
            {draft.blocked && (
                <p role="alert" className="mt-2 font-medium text-danger">
                    {t.contrastFail}
                </p>
            )}
        </div>
    );
}

export function PaletteField({
    draft,
    presets,
    error,
}: {
    draft: ThemeDraft;
    presets: PalettePreset[];
    error?: string;
}) {
    return (
        <div className="space-y-1">
            <label className={`block ${labelClass}`} htmlFor="palette_key">
                {t.paletteLabel}
            </label>
            <Select
                id="palette_key"
                name="palette_key"
                value={draft.paletteKey}
                onChange={(e) => draft.changePalette(e.target.value)}
            >
                {presets.map((preset) => (
                    <option key={preset.key} value={preset.key}>
                        {preset.label}
                    </option>
                ))}
                <option value="custom">{t.customPaletteOption}</option>
            </Select>
            <FieldError name="palette_key">{error}</FieldError>
        </div>
    );
}

export function FontPairField({
    draft,
    presets,
    error,
}: {
    draft: ThemeDraft;
    presets: FontPairPreset[];
    error?: string;
}) {
    return (
        <div className="space-y-1">
            <label className={`block ${labelClass}`} htmlFor="font_pair_key">
                {t.fontPairLabel}
            </label>
            <Select
                id="font_pair_key"
                name="font_pair_key"
                value={draft.fontPairKey}
                onChange={(e) => draft.setFontPairKey(e.target.value)}
                options={presets.map((font) => ({ value: font.key, label: font.label }))}
            />
            <FieldError name="font_pair_key">{error}</FieldError>
        </div>
    );
}

/**
 * Live preview of the public site. It uses the public-site tokens (navy, sand, gold, ink) driven by
 * `siteThemeVars`, not the ERP design system, because it shows the firm's website (white on navy, as
 * the site header; the contrast check covers it), not the app.
 */
export function ThemePreview({
    preview,
    logoUrl,
    firmName,
}: {
    preview: SiteTheme;
    logoUrl: string | null;
    firmName: string;
}) {
    return (
        <div style={siteThemeVars(preview)} className="overflow-hidden rounded-control border border-border-strong">
            <div className="bg-navy px-4 py-3 text-white">
                <div className="flex items-center gap-3">
                    {logoUrl && <img src={logoUrl} alt={firmName} className="h-8 w-auto object-contain" />}
                    <span className="font-display text-lg">{firmName}</span>
                </div>
                <p className="mt-1 text-xs text-gold-on-navy">{t.previewTitle}</p>
            </div>
            <div className="bg-sand p-4 font-body text-ink">
                <p className="font-display text-xl text-ink-strong">{t.previewHeading}</p>
                <p className="mt-1 text-sm">{t.previewBody}</p>
                <span className="mt-3 inline-block bg-gold px-3 py-1.5 font-display text-sm text-ink-strong">
                    {t.previewButton}
                </span>
            </div>
        </div>
    );
}
