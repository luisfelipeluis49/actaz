import { Form } from '@inertiajs/react';

import { formatIsoDateBR } from '../../../i18n/cases';
import { siteIdentityText as text } from '../../../i18n/siteIdentity';
import { useUploadCheck } from '../../../lib/useUploadCheck';
import { Reveal } from '../../motion';
import type { FontPairPreset, PalettePreset, SiteTheme } from '../../site/siteTheme';
import { Button, Section } from '../../ui';
import { labelClass, mutedText } from '../AdmUi';
import { cardWidth, FieldError } from './fields';
import { ContrastPanel, CustomColorFields, FontPairField, PaletteField, ThemePreview } from './ThemeFields';
import { type ThemeDraft, useThemeDraft } from './useThemeDraft';

const t = text.siteThemeSettings;

type SectionProps = {
    firmId: number;
    firmName: string;
    theme: SiteTheme;
    palettePresets: PalettePreset[];
    fontPairPresets: FontPairPreset[];
};

function ThemeForm({ props, draft }: { props: SectionProps; draft: ThemeDraft }) {
    const { firmId, firmName, theme } = props;
    return (
        <Form
            action={`/adm/site-identity/${firmId}/theme`}
            method="put"
            className="space-y-4"
            options={{ preserveScroll: true }}
        >
            {({ errors, processing }) => (
                <>
                    <PaletteField draft={draft} presets={props.palettePresets} error={errors.palette_key} />
                    {draft.isCustom && (
                        <Reveal className="space-y-4">
                            <CustomColorFields draft={draft} errors={errors} />
                            <ContrastPanel draft={draft} />
                        </Reveal>
                    )}
                    <FontPairField draft={draft} presets={props.fontPairPresets} error={errors.font_pair_key} />
                    <ThemePreview preview={draft.preview} logoUrl={theme.logo_url} firmName={firmName} />
                    <input type="hidden" name="theme_revision" value={String(theme.revision)} />
                    <div className="flex flex-wrap items-center gap-3">
                        <Button type="submit" disabled={processing || draft.blocked}>
                            {processing ? text.saving : t.saveAction}
                        </Button>
                    </div>
                    <FieldError name="theme_revision">{errors.theme_revision}</FieldError>
                </>
            )}
        </Form>
    );
}

function ResetForm({ firmId, revision }: { firmId: number; revision: number }) {
    return (
        <Form action={`/adm/site-identity/${firmId}/theme/reset`} method="post" options={{ preserveScroll: true }}>
            {({ processing }) => (
                <>
                    <input type="hidden" name="theme_revision" value={String(revision)} />
                    <Button type="submit" variant="secondary" size="sm" disabled={processing}>
                        {t.resetAction}
                    </Button>
                </>
            )}
        </Form>
    );
}

type AssetProps = {
    firmId: number;
    firmName: string;
    revision: number;
    kind: 'logo' | 'favicon';
    url: string | null;
};

const ASSETS = {
    logo: { title: t.logoTitle, help: t.logoHelp, upload: t.logoUploadAction, img: 'h-12 w-auto bg-navy p-1' },
    favicon: { title: t.faviconTitle, help: t.faviconHelp, upload: t.faviconUploadAction, img: 'h-8 w-8' },
};

function FileInput({ kind, take }: { kind: AssetProps['kind']; take: (input: HTMLInputElement) => File | null }) {
    return (
        <input
            id={`theme_${kind}`}
            name={kind}
            type="file"
            accept="image/png,image/jpeg,image/webp"
            onChange={(e) => take(e.currentTarget)}
            className="ax-focus-ring block w-full rounded-control text-sm text-foreground file:mr-3 file:rounded-control file:border file:border-border-strong file:bg-surface file:px-3 file:py-1.5 file:text-sm file:font-medium file:text-foreground"
        />
    );
}

function AssetForm({ firmId, firmName, revision, kind, url }: AssetProps) {
    const a = ASSETS[kind];
    const check = useUploadCheck(kind);
    return (
        <Form
            action={`/adm/site-identity/${firmId}/theme/${kind}`}
            method="post"
            encType="multipart/form-data"
            className="space-y-2"
            options={{ preserveScroll: true }}
            onHttpException={check.onHttpException}
        >
            {({ errors, processing }) => (
                <>
                    <label className={`block ${labelClass}`} htmlFor={`theme_${kind}`}>
                        {a.title}
                    </label>
                    <p className="text-xs text-foreground-muted">{a.help}</p>
                    {url && (
                        <img
                            src={url}
                            alt={firmName}
                            className={`${a.img} rounded-control border border-border object-contain`}
                        />
                    )}
                    {!url && kind === 'logo' && <p className="text-xs text-foreground-muted">{t.noLogo}</p>}
                    <FileInput kind={kind} take={check.take} />
                    <input type="hidden" name="theme_revision" value={String(revision)} />
                    <Button type="submit" variant="secondary" size="sm" disabled={processing}>
                        {processing ? text.saving : a.upload}
                    </Button>
                    <FieldError name={kind}>{check.problem ?? errors[kind]}</FieldError>
                </>
            )}
        </Form>
    );
}

/** The public website's palette, fonts, logo and favicon, with a live preview and contrast gate. */
export function SiteThemeSection(props: SectionProps) {
    const { firmId, firmName, theme } = props;
    const draft = useThemeDraft(theme, props.palettePresets, props.fontPairPresets);
    const asset = { firmId, firmName, revision: theme.revision };
    return (
        <Section title={t.title} description={t.details} className={cardWidth}>
            <div className="space-y-5">
                <p className={mutedText}>
                    {theme.updated_on ? `${t.confirmed} ${formatIsoDateBR(theme.updated_on)}.` : t.notConfirmed}
                </p>
                <ThemeForm props={props} draft={draft} />
                <ResetForm firmId={firmId} revision={theme.revision} />
                <div className="grid gap-4 border-t border-border pt-4 sm:grid-cols-2">
                    <AssetForm {...asset} kind="logo" url={theme.logo_url} />
                    <AssetForm {...asset} kind="favicon" url={theme.favicon_url} />
                </div>
            </div>
        </Section>
    );
}
