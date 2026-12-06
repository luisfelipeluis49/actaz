import { Form, Head, usePage } from '@inertiajs/react';
import { type ComponentProps, type ReactNode, useState } from 'react';
import {
    evaluateCustomContrast,
    type FontPairPreset,
    type PalettePreset,
    type SiteTheme,
    siteThemeVars,
} from '../../../components/site/siteTheme';
import { formatIsoDateBR } from '../../../i18n/cases';
import { siteIdentityText as text } from '../../../i18n/siteIdentity';
import ErpLayout from '../../../layouts/ErpLayout';

interface Props {
    firm_id: number;
    firm_name: string;
    identity: {
        responsible_name: string | null;
        registrations: { state: string; number: string }[];
        revocation_email: string | null;
        revocation_phone: string | null;
        website_assistant_enabled: boolean;
        transfer_basis_confirmed_on: string | null;
        transfer_mechanism: string | null;
        transfer_destination_countries: string | null;
        transfer_settings_revision: number;
        erp_ai_enabled: boolean;
        erp_ai_confirmed_on: string | null;
        erp_ai_auto_run_read_only: boolean;
        erp_ai_auto_run_confirmed_on: string | null;
        microsoft_connector_enabled: boolean;
        microsoft_connector_confirmed_on: string | null;
        microsoft_connector_revision: number;
        ai_max_tier: 'fast' | 'balanced' | 'reasoning';
        ai_monthly_token_budget: number | null;
        ai_classifier_enabled: boolean;
        ai_limits_confirmed_on: string | null;
        ai_monthly_tokens_used: number;
    };
    theme: SiteTheme;
    theme_presets: PalettePreset[];
    font_pair_presets: FontPairPreset[];
}

const fieldClass =
    'w-full rounded-md border border-slate-500 bg-white px-3 py-2 text-base focus-visible:outline-2 focus-visible:outline-indigo-700 aria-invalid:border-red-700';

export default function SiteIdentity({ firm_id, firm_name, identity, theme, theme_presets, font_pair_presets }: Props) {
    const { status, siteIdentity } = usePage<{
        status?: string | null;
        siteIdentity: { missing: string[] };
    }>().props;
    const registrations = identity.registrations.map(({ state, number }) => `${state} ${number}`).join('\n');

    return (
        <ErpLayout firmName={firm_name} title={text.settings}>
            <Head title={text.settings} />
            <div className="mb-4 max-w-2xl space-y-3 text-sm text-slate-700">
                <p>{text.publicationHelp}</p>
                {siteIdentity.missing.length === 0 && <p>{text.publicationReady}</p>}
                <div role="status">{status && <p className="text-emerald-800">{status}</p>}</div>
            </div>
            <Form
                action={`/adm/site-identity/${firm_id}`}
                method="patch"
                className="flex max-w-2xl flex-col gap-5 rounded-lg border border-slate-200 bg-white p-5"
                options={{ preserveScroll: true }}
            >
                {({ errors, processing }) => (
                    <>
                        <IdentityField
                            name="responsible_name"
                            label={text.missing.responsible_name}
                            error={errors.responsible_name}
                            defaultValue={identity.responsible_name ?? ''}
                            maxLength={160}
                        />
                        <div className="space-y-1">
                            <label className="block font-medium" htmlFor="registrations">
                                {text.registrationsLabel}
                            </label>
                            <p id="registrations-help" className="text-sm text-slate-700">
                                {text.registrationsHelp}
                            </p>
                            <textarea
                                id="registrations"
                                name="registrations"
                                className={fieldClass}
                                rows={3}
                                maxLength={300}
                                defaultValue={registrations}
                                aria-invalid={errors.registrations ? true : undefined}
                                aria-describedby={
                                    errors.registrations
                                        ? 'registrations-help registrations-error'
                                        : 'registrations-help'
                                }
                            />
                            <FieldError name="registrations">{errors.registrations}</FieldError>
                        </div>
                        <fieldset className="space-y-3">
                            <legend className="font-medium">{text.revocationTitle}</legend>
                            <p className="text-sm text-slate-700">{text.revocationHelp}</p>
                            <IdentityField
                                name="revocation_email"
                                label={text.email}
                                type="email"
                                error={errors.revocation_email}
                                defaultValue={identity.revocation_email ?? ''}
                                maxLength={254}
                            />
                            <IdentityField
                                name="revocation_phone"
                                label={text.phone}
                                type="tel"
                                error={errors.revocation_phone}
                                defaultValue={identity.revocation_phone ?? ''}
                                maxLength={30}
                            />
                        </fieldset>
                        <fieldset className="space-y-3 rounded-md border border-slate-300 p-4">
                            <legend className="px-1 font-medium">{text.assistantSettings.title}</legend>
                            <p className="text-sm text-slate-700">{text.assistantSettings.details}</p>
                            <p className="text-sm text-slate-700">{text.assistantSettings.gates}</p>
                            <div className="space-y-1">
                                <label className="block font-medium" htmlFor="transfer_mechanism">
                                    {text.assistantSettings.mechanismLabel}
                                </label>
                                <select
                                    id="transfer_mechanism"
                                    name="transfer_mechanism"
                                    className={fieldClass}
                                    defaultValue={identity.transfer_mechanism ?? 'anpd_standard_contractual_clauses'}
                                    aria-describedby="transfer-mechanism-help"
                                >
                                    <option value="anpd_standard_contractual_clauses">
                                        {text.assistantSettings.mechanismOption}
                                    </option>
                                </select>
                                <p id="transfer-mechanism-help" className="text-sm text-slate-700">
                                    {text.assistantSettings.mechanismOption}
                                </p>
                            </div>
                            <div className="space-y-1">
                                <label className="block font-medium" htmlFor="transfer_destination_countries">
                                    {text.assistantSettings.destinationLabel}
                                </label>
                                <textarea
                                    id="transfer_destination_countries"
                                    name="transfer_destination_countries"
                                    className={fieldClass}
                                    rows={2}
                                    maxLength={300}
                                    defaultValue={identity.transfer_destination_countries ?? ''}
                                    aria-describedby="transfer-destination-help"
                                />
                                <p id="transfer-destination-help" className="text-sm text-slate-700">
                                    {text.assistantSettings.destinationHelp}{' '}
                                    <a
                                        className="underline"
                                        href="https://datacenters.google/locations/"
                                        target="_blank"
                                        rel="noreferrer"
                                    >
                                        {text.assistantSettings.destinationLocationsLink}
                                    </a>
                                </p>
                            </div>
                            <p className="text-sm text-slate-700">
                                {text.assistantSettings.sources}{' '}
                                <a
                                    className="underline"
                                    href="https://business.safety.google/processorterms/"
                                    target="_blank"
                                    rel="noreferrer"
                                >
                                    {text.assistantSettings.processorTermsLink}
                                </a>
                                {' · '}
                                <a
                                    className="underline"
                                    href="https://www.gov.br/anpd/pt-br/acesso-a-informacao/institucional/atos-normativos/regulamentacoes_anpd/resolucao-cd-anpd-no-19-de-23-de-agosto-de-2024"
                                    target="_blank"
                                    rel="noreferrer"
                                >
                                    {text.assistantSettings.anpdResolutionLink}
                                </a>
                            </p>
                            <p className="text-sm text-slate-700">
                                {identity.transfer_basis_confirmed_on
                                    ? text.assistantSettings.confirmed +
                                      ' ' +
                                      formatIsoDateBR(identity.transfer_basis_confirmed_on) +
                                      '.'
                                    : text.assistantSettings.notConfirmed}
                            </p>
                        </fieldset>
                        <button
                            type="submit"
                            disabled={processing}
                            className="self-start rounded-md bg-indigo-700 px-4 py-2 font-semibold text-white focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-700 disabled:opacity-60"
                        >
                            {processing ? text.saving : text.save}
                        </button>
                    </>
                )}
            </Form>
            <Form
                action={'/adm/site-identity/' + firm_id + '/website-assistant'}
                method="post"
                className="mt-4 flex max-w-2xl items-start gap-4"
                options={{ preserveScroll: true }}
            >
                {({ errors, processing }) => (
                    <div>
                        <p className="mb-2 text-sm text-slate-700">
                            {identity.website_assistant_enabled
                                ? text.assistantSettings.enabledStatus
                                : text.assistantSettings.disabledStatus}
                        </p>
                        <input
                            type="hidden"
                            name="action"
                            value={identity.website_assistant_enabled ? 'disable' : 'enable'}
                        />
                        <input
                            type="hidden"
                            name="transfer_settings_revision"
                            value={String(identity.transfer_settings_revision)}
                        />
                        <button
                            type="submit"
                            disabled={processing}
                            className="rounded-md border border-indigo-700 px-4 py-2 font-semibold text-indigo-800 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-700 disabled:opacity-60"
                        >
                            {processing
                                ? text.saving
                                : identity.website_assistant_enabled
                                  ? text.assistantSettings.disableAction
                                  : text.assistantSettings.enableAction}
                        </button>
                        {errors.transfer_destination_countries && (
                            <p role="alert" className="mt-2 text-sm text-red-700">
                                {errors.transfer_destination_countries}
                            </p>
                        )}
                    </div>
                )}
            </Form>
            <Form
                action={'/adm/site-identity/' + firm_id + '/erp-ai'}
                method="post"
                className="mt-6 flex max-w-2xl items-start gap-4 rounded-md border border-slate-200 bg-white p-4"
                options={{ preserveScroll: true }}
            >
                {({ errors, processing }) => (
                    <div>
                        <h2 className="font-medium text-slate-900">{text.erpAiSettings.title}</h2>
                        <p className="mt-1 text-sm text-slate-700">{text.erpAiSettings.details}</p>
                        <p className="mt-2 text-sm text-slate-700">
                            {identity.erp_ai_confirmed_on
                                ? `${text.erpAiSettings.confirmed} ${formatIsoDateBR(identity.erp_ai_confirmed_on)}.`
                                : text.erpAiSettings.notConfirmed}
                        </p>
                        <p className="mt-1 mb-3 text-sm font-medium text-slate-800">
                            {identity.erp_ai_enabled
                                ? text.erpAiSettings.enabledStatus
                                : text.erpAiSettings.disabledStatus}
                        </p>
                        <input type="hidden" name="action" value={identity.erp_ai_enabled ? 'disable' : 'enable'} />
                        <input
                            type="hidden"
                            name="transfer_settings_revision"
                            value={String(identity.transfer_settings_revision)}
                        />
                        <button
                            type="submit"
                            disabled={processing}
                            className="rounded-md border border-indigo-700 px-4 py-2 font-semibold text-indigo-800 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-700 disabled:opacity-60"
                        >
                            {processing
                                ? text.saving
                                : identity.erp_ai_enabled
                                  ? text.erpAiSettings.disableAction
                                  : text.erpAiSettings.enableAction}
                        </button>
                        {errors.transfer_destination_countries && (
                            <p role="alert" className="mt-2 text-sm text-red-700">
                                {errors.transfer_destination_countries}
                            </p>
                        )}
                    </div>
                )}
            </Form>
            <Form
                action={'/adm/site-identity/' + firm_id + '/erp-ai-auto-run'}
                method="post"
                className="mt-4 flex max-w-2xl items-start gap-4 rounded-md border border-slate-200 bg-white p-4"
                options={{ preserveScroll: true }}
            >
                {({ errors, processing }) => (
                    <div>
                        <h3 className="font-medium text-slate-900">{text.erpAiSettings.autoRunTitle}</h3>
                        <p className="mt-1 text-sm text-slate-700">{text.erpAiSettings.autoRunDetails}</p>
                        {identity.erp_ai_auto_run_confirmed_on && (
                            <p className="mt-1 text-sm text-slate-700">
                                {`${text.erpAiSettings.autoRunConfirmed} ${formatIsoDateBR(identity.erp_ai_auto_run_confirmed_on)}.`}
                            </p>
                        )}
                        <p className="mt-2 mb-3 text-sm font-medium text-slate-800">
                            {identity.erp_ai_auto_run_read_only
                                ? text.erpAiSettings.autoRunEnabledStatus
                                : text.erpAiSettings.autoRunDisabledStatus}
                        </p>
                        {!identity.erp_ai_auto_run_read_only && (
                            <label className="mb-3 flex items-start gap-2 text-sm text-slate-800">
                                <input
                                    type="checkbox"
                                    name="confirmed"
                                    value="true"
                                    required
                                    disabled={!identity.erp_ai_enabled}
                                    className="mt-1 h-4 w-4 rounded border-slate-400 text-indigo-700"
                                />
                                <span>{text.erpAiSettings.autoRunConfirmLabel}</span>
                            </label>
                        )}
                        <input
                            type="hidden"
                            name="action"
                            value={identity.erp_ai_auto_run_read_only ? 'disable' : 'enable'}
                        />
                        <input
                            type="hidden"
                            name="transfer_settings_revision"
                            value={String(identity.transfer_settings_revision)}
                        />
                        <button
                            type="submit"
                            disabled={processing || !identity.erp_ai_enabled}
                            className="rounded-md border border-indigo-700 px-4 py-2 font-semibold text-indigo-800 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-700 disabled:opacity-60"
                        >
                            {processing
                                ? text.saving
                                : identity.erp_ai_auto_run_read_only
                                  ? text.erpAiSettings.autoRunDisableAction
                                  : text.erpAiSettings.autoRunEnableAction}
                        </button>
                        {errors.erp_ai_auto_run_read_only && (
                            <p role="alert" className="mt-2 text-sm text-red-700">
                                {errors.erp_ai_auto_run_read_only}
                            </p>
                        )}
                    </div>
                )}
            </Form>

            <Form
                action={'/adm/site-identity/' + firm_id + '/ai-limits'}
                method="post"
                className="mt-4 flex max-w-2xl items-start gap-4 rounded-md border border-slate-200 bg-white p-4"
                options={{ preserveScroll: true }}
            >
                {({ errors, processing }) => (
                    <div className="w-full space-y-3">
                        <h3 className="font-medium text-slate-900">{text.aiLimitsSettings.title}</h3>
                        <p className="text-sm text-slate-700">{text.aiLimitsSettings.details}</p>
                        <p className="text-sm text-slate-700">
                            {identity.ai_limits_confirmed_on
                                ? `${text.aiLimitsSettings.confirmed} ${formatIsoDateBR(identity.ai_limits_confirmed_on)}.`
                                : text.aiLimitsSettings.notConfirmed}
                        </p>
                        <p className="text-sm font-medium text-slate-800">
                            {text.aiLimitsSettings.monthlyUsageLabel}{' '}
                            {identity.ai_monthly_tokens_used.toLocaleString('pt-BR')}{' '}
                            {text.aiLimitsSettings.tokensSuffix}
                        </p>
                        <div>
                            <label htmlFor="ai_max_tier" className="mb-1 block text-sm font-medium text-slate-800">
                                {text.aiLimitsSettings.maxTierLabel}
                            </label>
                            <select
                                id="ai_max_tier"
                                name="max_tier"
                                defaultValue={identity.ai_max_tier}
                                className={fieldClass}
                            >
                                {text.aiLimitsSettings.tierOptions.map((option) => (
                                    <option key={option.value} value={option.value}>
                                        {option.label}
                                    </option>
                                ))}
                            </select>
                            {errors.max_tier && (
                                <p role="alert" className="mt-1 text-sm text-red-700">
                                    {errors.max_tier}
                                </p>
                            )}
                        </div>
                        <div>
                            <label
                                htmlFor="ai_monthly_token_budget"
                                className="mb-1 block text-sm font-medium text-slate-800"
                            >
                                {text.aiLimitsSettings.budgetLabel}
                            </label>
                            <input
                                id="ai_monthly_token_budget"
                                name="monthly_token_budget"
                                type="number"
                                min={0}
                                max={1000000000000}
                                step={1}
                                defaultValue={identity.ai_monthly_token_budget ?? ''}
                                placeholder={text.aiLimitsSettings.budgetPlaceholder}
                                className={fieldClass}
                            />
                            {errors.monthly_token_budget && (
                                <p role="alert" className="mt-1 text-sm text-red-700">
                                    {errors.monthly_token_budget}
                                </p>
                            )}
                        </div>
                        <label className="flex items-start gap-2 text-sm text-slate-800">
                            <input
                                type="checkbox"
                                name="classifier_enabled"
                                value="true"
                                defaultChecked={identity.ai_classifier_enabled}
                                className="mt-1 h-4 w-4 rounded border-slate-400 text-indigo-700"
                            />
                            <span>{text.aiLimitsSettings.classifierLabel}</span>
                        </label>
                        <input
                            type="hidden"
                            name="transfer_settings_revision"
                            value={String(identity.transfer_settings_revision)}
                        />
                        <button
                            type="submit"
                            disabled={processing}
                            className="rounded-md border border-indigo-700 px-4 py-2 font-semibold text-indigo-800 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-700 disabled:opacity-60"
                        >
                            {processing ? text.saving : text.aiLimitsSettings.saveAction}
                        </button>
                        {errors.ai_limits && (
                            <p role="alert" className="mt-2 text-sm text-red-700">
                                {errors.ai_limits}
                            </p>
                        )}
                    </div>
                )}
            </Form>

            <Form
                action={'/adm/site-identity/' + firm_id + '/microsoft-connector'}
                method="post"
                className="mt-6 flex max-w-2xl items-start gap-4 rounded-md border border-slate-200 bg-white p-4"
                options={{ preserveScroll: true }}
            >
                {({ errors, processing }) => (
                    <div>
                        <h2 className="font-medium text-slate-900">{text.microsoftConnectorSettings.title}</h2>
                        <p className="mt-1 text-sm text-slate-700">{text.microsoftConnectorSettings.details}</p>
                        <p className="mt-2 text-sm text-slate-700">
                            {identity.microsoft_connector_confirmed_on
                                ? `${text.microsoftConnectorSettings.confirmed} ${formatIsoDateBR(identity.microsoft_connector_confirmed_on)}.`
                                : text.microsoftConnectorSettings.notConfirmed}
                        </p>
                        <p className="mt-1 mb-3 text-sm font-medium text-slate-800">
                            {identity.microsoft_connector_enabled
                                ? text.microsoftConnectorSettings.enabledStatus
                                : text.microsoftConnectorSettings.disabledStatus}
                        </p>
                        <input
                            type="hidden"
                            name="action"
                            value={identity.microsoft_connector_enabled ? 'disable' : 'enable'}
                        />
                        <input
                            type="hidden"
                            name="microsoft_connector_revision"
                            value={String(identity.microsoft_connector_revision)}
                        />
                        <button
                            type="submit"
                            disabled={processing}
                            className="rounded-md border border-indigo-700 px-4 py-2 font-semibold text-indigo-800 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-700 disabled:opacity-60"
                        >
                            {processing
                                ? text.saving
                                : identity.microsoft_connector_enabled
                                  ? text.microsoftConnectorSettings.disableAction
                                  : text.microsoftConnectorSettings.enableAction}
                        </button>
                        {errors.microsoft_connector_revision && (
                            <p role="alert" className="mt-2 text-sm text-red-700">
                                {errors.microsoft_connector_revision}
                            </p>
                        )}
                    </div>
                )}
            </Form>

            <SiteThemeSection
                firmId={firm_id}
                firmName={firm_name}
                theme={theme}
                palettePresets={theme_presets}
                fontPairPresets={font_pair_presets}
            />
        </ErpLayout>
    );
}

function IdentityField({
    name,
    label,
    error,
    ...input
}: ComponentProps<'input'> & { name: string; label: string; error?: string }) {
    return (
        <div className="space-y-1">
            <label className="block font-medium" htmlFor={name}>
                {label}
            </label>
            <input
                {...input}
                id={name}
                name={name}
                className={fieldClass}
                aria-invalid={error ? true : undefined}
                aria-describedby={error ? `${name}-error` : undefined}
            />
            <FieldError name={name}>{error}</FieldError>
        </div>
    );
}

function FieldError({ name, children }: { name: string; children: ReactNode }) {
    return (
        <div id={`${name}-error`} role="alert" className="text-sm text-red-700">
            {children}
        </div>
    );
}

function SiteThemeSection({
    firmId,
    firmName,
    theme,
    palettePresets,
    fontPairPresets,
}: {
    firmId: number;
    firmName: string;
    theme: SiteTheme;
    palettePresets: PalettePreset[];
    fontPairPresets: FontPairPreset[];
}) {
    const [paletteKey, setPaletteKey] = useState(theme.palette_key);
    const [fontPairKey, setFontPairKey] = useState(theme.font_pair_key);
    const [primaryColor, setPrimaryColor] = useState(theme.colors.primary);
    const [accentColor, setAccentColor] = useState(theme.colors.accent);
    const [surfaceColor, setSurfaceColor] = useState(theme.colors.surface);
    const [textColor, setTextColor] = useState(theme.colors.text);

    const activePreset = palettePresets.find((p) => p.key === paletteKey);
    const activeFont = fontPairPresets.find((f) => f.key === fontPairKey) ?? fontPairPresets[0];
    const previewColors = activePreset
        ? activePreset.colors
        : {
              ...theme.colors,
              primary: primaryColor,
              primary_deep: primaryColor,
              accent: accentColor,
              accent_on_primary: accentColor,
              surface: surfaceColor,
              text: textColor,
              text_strong: textColor,
          };
    const previewTheme: SiteTheme = {
        ...theme,
        palette_key: paletteKey,
        colors: previewColors,
        font_pair_key: fontPairKey,
        font_display: activeFont?.display ?? theme.font_display,
        font_body: activeFont?.body ?? theme.font_body,
    };

    const contrast = evaluateCustomContrast(
        previewColors.primary,
        previewColors.accent,
        previewColors.surface,
        previewColors.text,
    );
    const isCustom = paletteKey === 'custom';
    const contrastBlocked = isCustom && !contrast.passes;

    const handlePaletteChange = (nextKey: string) => {
        setPaletteKey(nextKey);
        const preset = palettePresets.find((p) => p.key === nextKey);
        if (preset) {
            setPrimaryColor(preset.colors.primary);
            setAccentColor(preset.colors.accent);
            setSurfaceColor(preset.colors.surface);
            setTextColor(preset.colors.text);
        }
    };

    const t = text.siteThemeSettings;

    return (
        <section className="mt-6 max-w-2xl space-y-5 rounded-md border border-slate-200 bg-white p-5">
            <div>
                <h2 className="font-medium text-slate-900">{t.title}</h2>
                <p className="mt-1 text-sm text-slate-700">{t.details}</p>
                <p className="mt-2 text-sm text-slate-700">
                    {theme.updated_on ? `${t.confirmed} ${formatIsoDateBR(theme.updated_on)}.` : t.notConfirmed}
                </p>
            </div>

            <Form
                action={`/adm/site-identity/${firmId}/theme`}
                method="put"
                className="space-y-4"
                options={{ preserveScroll: true }}
            >
                {({ errors, processing }) => (
                    <>
                        <div className="space-y-1">
                            <label className="block font-medium" htmlFor="palette_key">
                                {t.paletteLabel}
                            </label>
                            <select
                                id="palette_key"
                                name="palette_key"
                                className={fieldClass}
                                value={paletteKey}
                                onChange={(e) => handlePaletteChange(e.target.value)}
                            >
                                {palettePresets.map((preset) => (
                                    <option key={preset.key} value={preset.key}>
                                        {preset.label}
                                    </option>
                                ))}
                                <option value="custom">{t.customPaletteOption}</option>
                            </select>
                            <FieldError name="palette_key">{errors.palette_key}</FieldError>
                        </div>

                        {isCustom && (
                            <div className="grid gap-4 sm:grid-cols-2">
                                <ColorHexField
                                    name="primary_color"
                                    label={t.primaryColorLabel}
                                    value={primaryColor}
                                    onChange={setPrimaryColor}
                                    error={errors.primary_color}
                                />
                                <ColorHexField
                                    name="accent_color"
                                    label={t.accentColorLabel}
                                    value={accentColor}
                                    onChange={setAccentColor}
                                    error={errors.accent_color}
                                />
                                <ColorHexField
                                    name="surface_color"
                                    label={t.surfaceColorLabel}
                                    value={surfaceColor}
                                    onChange={setSurfaceColor}
                                    error={errors.surface_color}
                                />
                                <ColorHexField
                                    name="text_color"
                                    label={t.textColorLabel}
                                    value={textColor}
                                    onChange={setTextColor}
                                    error={errors.text_color}
                                />
                            </div>
                        )}

                        {isCustom && (
                            <div className="rounded-md border border-slate-200 bg-slate-50 p-3 text-sm">
                                <p className="font-medium text-slate-900">{t.contrastTitle}</p>
                                <ul className="mt-2 space-y-1">
                                    <ContrastRow
                                        label={t.contrastTextSurface}
                                        ratio={contrast.textOnSurface}
                                        min={4.5}
                                    />
                                    <ContrastRow
                                        label={t.contrastTextPrimary}
                                        ratio={contrast.whiteOnPrimary}
                                        min={4.5}
                                    />
                                    <ContrastRow
                                        label={t.contrastAccentSurface}
                                        ratio={contrast.accentOnSurface}
                                        min={3.0}
                                    />
                                    <ContrastRow
                                        label={t.contrastTextAccent}
                                        ratio={contrast.textStrongOnAccent}
                                        min={4.5}
                                    />
                                </ul>
                                {contrastBlocked && (
                                    <p role="alert" className="mt-2 font-medium text-red-700">
                                        {t.contrastFail}
                                    </p>
                                )}
                            </div>
                        )}

                        <div className="space-y-1">
                            <label className="block font-medium" htmlFor="font_pair_key">
                                {t.fontPairLabel}
                            </label>
                            <select
                                id="font_pair_key"
                                name="font_pair_key"
                                className={fieldClass}
                                value={fontPairKey}
                                onChange={(e) => setFontPairKey(e.target.value)}
                            >
                                {fontPairPresets.map((font) => (
                                    <option key={font.key} value={font.key}>
                                        {font.label}
                                    </option>
                                ))}
                            </select>
                            <FieldError name="font_pair_key">{errors.font_pair_key}</FieldError>
                        </div>

                        <div
                            style={siteThemeVars(previewTheme)}
                            className="overflow-hidden rounded-md border border-slate-300"
                        >
                            <div className="bg-navy px-4 py-3 text-white">
                                <div className="flex items-center gap-3">
                                    {theme.logo_url && (
                                        <img
                                            src={theme.logo_url}
                                            alt={firmName}
                                            className="h-8 w-auto object-contain"
                                        />
                                    )}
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

                        <input type="hidden" name="theme_revision" value={String(theme.revision)} />
                        <div className="flex flex-wrap items-center gap-3">
                            <button
                                type="submit"
                                disabled={processing || contrastBlocked}
                                className="rounded-md bg-indigo-700 px-4 py-2 font-semibold text-white focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-700 disabled:opacity-60"
                            >
                                {processing ? text.saving : t.saveAction}
                            </button>
                        </div>
                        <FieldError name="theme_revision">{errors.theme_revision}</FieldError>
                    </>
                )}
            </Form>

            <Form action={`/adm/site-identity/${firmId}/theme/reset`} method="post" options={{ preserveScroll: true }}>
                {({ processing }) => (
                    <>
                        <input type="hidden" name="theme_revision" value={String(theme.revision)} />
                        <button
                            type="submit"
                            disabled={processing}
                            className="rounded-md border border-slate-400 px-3 py-1.5 text-sm font-medium text-slate-800 hover:bg-slate-100 disabled:opacity-60"
                        >
                            {t.resetAction}
                        </button>
                    </>
                )}
            </Form>

            <div className="grid gap-4 border-t border-slate-200 pt-4 sm:grid-cols-2">
                <Form
                    action={`/adm/site-identity/${firmId}/theme/logo`}
                    method="post"
                    encType="multipart/form-data"
                    className="space-y-2"
                    options={{ preserveScroll: true }}
                >
                    {({ errors, processing }) => (
                        <>
                            <label className="block font-medium" htmlFor="theme_logo">
                                {t.logoTitle}
                            </label>
                            <p className="text-xs text-slate-700">{t.logoHelp}</p>
                            {theme.logo_url ? (
                                <img
                                    src={theme.logo_url}
                                    alt={firmName}
                                    className="h-12 w-auto rounded border border-slate-200 bg-slate-900 p-1 object-contain"
                                />
                            ) : (
                                <p className="text-xs text-slate-600">{t.noLogo}</p>
                            )}
                            <input
                                id="theme_logo"
                                name="logo"
                                type="file"
                                accept="image/png,image/jpeg,image/webp"
                                className="block w-full text-sm text-slate-700"
                            />
                            <input type="hidden" name="theme_revision" value={String(theme.revision)} />
                            <button
                                type="submit"
                                disabled={processing}
                                className="rounded-md border border-indigo-700 px-3 py-1.5 text-sm font-semibold text-indigo-800 disabled:opacity-60"
                            >
                                {processing ? text.saving : t.logoUploadAction}
                            </button>
                            <FieldError name="logo">{errors.logo}</FieldError>
                        </>
                    )}
                </Form>

                <Form
                    action={`/adm/site-identity/${firmId}/theme/favicon`}
                    method="post"
                    encType="multipart/form-data"
                    className="space-y-2"
                    options={{ preserveScroll: true }}
                >
                    {({ errors, processing }) => (
                        <>
                            <label className="block font-medium" htmlFor="theme_favicon">
                                {t.faviconTitle}
                            </label>
                            <p className="text-xs text-slate-700">{t.faviconHelp}</p>
                            {theme.favicon_url && (
                                <img
                                    src={theme.favicon_url}
                                    alt={firmName}
                                    className="h-8 w-8 rounded border border-slate-200 object-contain"
                                />
                            )}
                            <input
                                id="theme_favicon"
                                name="favicon"
                                type="file"
                                accept="image/png,image/jpeg,image/webp"
                                className="block w-full text-sm text-slate-700"
                            />
                            <input type="hidden" name="theme_revision" value={String(theme.revision)} />
                            <button
                                type="submit"
                                disabled={processing}
                                className="rounded-md border border-indigo-700 px-3 py-1.5 text-sm font-semibold text-indigo-800 disabled:opacity-60"
                            >
                                {processing ? text.saving : t.faviconUploadAction}
                            </button>
                            <FieldError name="favicon">{errors.favicon}</FieldError>
                        </>
                    )}
                </Form>
            </div>
        </section>
    );
}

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
            <label className="block text-sm font-medium" htmlFor={name}>
                {label}
            </label>
            <div className="flex items-center gap-2">
                <input
                    type="color"
                    aria-label={label}
                    value={/^#[0-9a-fA-F]{6}$/.test(value) ? value : '#000000'}
                    onChange={(e) => onChange(e.target.value)}
                    className="h-9 w-11 shrink-0 cursor-pointer rounded border border-slate-400"
                />
                <input
                    id={name}
                    name={name}
                    type="text"
                    maxLength={7}
                    value={value}
                    onChange={(e) => onChange(e.target.value)}
                    className={fieldClass}
                />
            </div>
            <FieldError name={name}>{error}</FieldError>
        </div>
    );
}

function ContrastRow({ label, ratio, min }: { label: string; ratio: number | null; min: number }) {
    const passes = ratio !== null && ratio >= min;
    return (
        <li className="flex items-center justify-between gap-2">
            <span>{label}</span>
            <span className={passes ? 'font-medium text-emerald-800' : 'font-medium text-red-700'}>
                {ratio !== null ? `${ratio.toFixed(2)}:1` : '—'} (
                {passes ? text.siteThemeSettings.contrastPass : 'WCAG AA'})
            </span>
        </li>
    );
}
