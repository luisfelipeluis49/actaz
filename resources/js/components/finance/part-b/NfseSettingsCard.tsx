import { router, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { invoicingText as text } from '../../../i18n/invoicing';
import { Badge, Button, Card, CardDescription, CardTitle, FormField, Input, Select } from '../../ui';
import type { FirmCertificateSummary, FirmNfseSettings, ProviderRoute } from './invoicing-types';

const checkbox = 'ax-focus-ring size-5 accent-primary';
const t = text.nfse;

type Props = {
    settings: FirmNfseSettings;
    route: ProviderRoute;
    certCustodyEnabled: boolean;
    certificates: FirmCertificateSummary[];
};

function CertOptInForm({ enabled }: { enabled: boolean }) {
    const form = useForm({ enabled, acknowledged: enabled });
    function submit(event: FormEvent) {
        event.preventDefault();
        form.post('/erp/financeiro/faturamento/nfse/certificado/opt-in', {
            preserveScroll: true,
            preserveState: 'errors',
        });
    }
    return (
        <form className="grid gap-3 rounded-control border border-border bg-surface-subtle p-4" onSubmit={submit}>
            <label className="flex items-center gap-3 text-sm text-foreground">
                <input
                    className={checkbox}
                    type="checkbox"
                    checked={form.data.enabled}
                    onChange={(event) => form.setData('enabled', event.target.checked)}
                />
                {t.certOptInCheck}
            </label>
            {form.data.enabled && (
                <label className="flex items-center gap-3 text-sm text-foreground-muted">
                    <input
                        className={checkbox}
                        type="checkbox"
                        checked={form.data.acknowledged}
                        onChange={(event) => form.setData('acknowledged', event.target.checked)}
                    />
                    {t.certOptInAck}
                </label>
            )}
            <Button type="submit" variant="secondary" className="justify-self-start" disabled={form.processing}>
                {t.saveCertOptIn}
            </Button>
        </form>
    );
}

function useCertUploadForm() {
    return useForm({
        label: '',
        pfx: null as File | null,
        pin: '',
        consent_accepted: false,
        consent_version: 'v1',
    });
}

type CertUpload = ReturnType<typeof useCertUploadForm>;

function CertUploadFields({ form }: { form: CertUpload }) {
    return (
        <>
            <FormField label={t.certLabel}>
                <Input required value={form.data.label} onChange={(e) => form.setData('label', e.target.value)} />
            </FormField>
            <FormField label={t.certPin}>
                <Input
                    required
                    type="password"
                    autoComplete="new-password"
                    value={form.data.pin}
                    onChange={(e) => form.setData('pin', e.target.value)}
                />
            </FormField>
            <div className="sm:col-span-2">
                <FormField label={t.certFile}>
                    <Input
                        required
                        className="py-1.5"
                        type="file"
                        accept=".pfx,.p12,application/x-pkcs12"
                        onChange={(e) => form.setData('pfx', e.target.files?.[0] ?? null)}
                    />
                </FormField>
            </div>
        </>
    );
}

function CertUploadForm() {
    const form = useCertUploadForm();
    function submit(event: FormEvent) {
        event.preventDefault();
        form.post('/erp/financeiro/faturamento/nfse/certificado', {
            forceFormData: true,
            preserveScroll: true,
            preserveState: 'errors',
            onSuccess: () => form.reset('pin', 'pfx'),
        });
    }
    return (
        <form className="grid gap-3 sm:grid-cols-2" encType="multipart/form-data" onSubmit={submit}>
            <CertUploadFields form={form} />
            <label className="flex items-center gap-3 text-sm text-foreground sm:col-span-2">
                <input
                    className={checkbox}
                    type="checkbox"
                    checked={form.data.consent_accepted}
                    onChange={(e) => form.setData('consent_accepted', e.target.checked)}
                />
                {t.certConsent}
            </label>
            <Button type="submit" variant="secondary" className="justify-self-start" disabled={form.processing}>
                {t.uploadCert}
            </Button>
        </form>
    );
}

function CertList({ certificates }: { certificates: FirmCertificateSummary[] }) {
    if (certificates.length === 0) {
        return <p className="text-sm text-foreground-muted">{t.noCerts}</p>;
    }
    return (
        <ul className="grid gap-2">
            {certificates.map((cert) => (
                <li
                    key={cert.id}
                    className="flex flex-wrap items-center justify-between gap-3 rounded-control border border-border p-3 text-sm"
                >
                    <div>
                        <p className="font-medium text-foreground">
                            {cert.label} · CNPJ {cert.cnpj}
                        </p>
                        <p className="text-xs text-foreground-muted">
                            {cert.subject_cn} · Validade: {cert.expires_at.slice(0, 10)}
                        </p>
                    </div>
                    <div className="flex items-center gap-2">
                        <Badge tone={cert.status === 'active' ? 'success' : 'neutral'}>{cert.status}</Badge>
                        {cert.status === 'active' && (
                            <Button
                                type="button"
                                variant="danger"
                                onClick={() =>
                                    router.delete(`/erp/financeiro/faturamento/nfse/certificado/${cert.id}`, {
                                        preserveScroll: true,
                                    })
                                }
                            >
                                {t.revokeCert}
                            </Button>
                        )}
                    </div>
                </li>
            ))}
        </ul>
    );
}

function useSettingsForm(settings: FirmNfseSettings) {
    return useForm({
        enabled: settings.enabled,
        environment: settings.environment,
        confirm_production: Boolean(settings.production_confirmed_at),
        cnpj: settings.cnpj ?? '',
        municipal_registration: settings.municipal_registration ?? '',
        municipality_ibge: settings.municipality_ibge ?? '',
        municipality_convenio: settings.municipality_convenio,
        formerly_simples_migrated: settings.formerly_simples_migrated,
        op_simp_nac: settings.op_simp_nac ?? '',
        reg_ap_trib_sn: settings.reg_ap_trib_sn ?? '',
        reg_esp_trib: settings.reg_esp_trib,
        national_service_code: settings.national_service_code ?? '',
        municipal_service_code: settings.municipal_service_code ?? '',
        nbs_code: settings.nbs_code ?? '',
        iss_rate_percent: settings.iss_rate_bps !== null ? (settings.iss_rate_bps / 100).toFixed(2) : '',
        dps_series: settings.dps_series ?? '',
    });
}

type SettingsForm = ReturnType<typeof useSettingsForm>;

function LocationCoreFields({ form }: { form: SettingsForm }) {
    return (
        <>
            <FormField label={t.environmentLabel}>
                <Select value={form.data.environment} onChange={(e) => form.setData('environment', e.target.value)}>
                    <option value="homologacao">{t.envHomologacao}</option>
                    <option value="producao">{t.envProducao}</option>
                </Select>
            </FormField>
            <FormField label={t.cnpjLabel}>
                <Input value={form.data.cnpj} onChange={(e) => form.setData('cnpj', e.target.value)} />
            </FormField>
            <FormField label={t.imLabel}>
                <Input
                    value={form.data.municipal_registration}
                    onChange={(e) => form.setData('municipal_registration', e.target.value)}
                />
            </FormField>
            <FormField label={t.ibgeLabel}>
                <Input
                    maxLength={7}
                    value={form.data.municipality_ibge}
                    onChange={(e) => form.setData('municipality_ibge', e.target.value)}
                />
            </FormField>
        </>
    );
}

function SimplesApuracaoField({ form }: { form: SettingsForm }) {
    if (form.data.op_simp_nac !== '3') {
        return null;
    }
    return (
        <FormField label={t.regApTribSnLabel}>
            <Select value={form.data.reg_ap_trib_sn} onChange={(e) => form.setData('reg_ap_trib_sn', e.target.value)}>
                <option value="">{t.regApSnUnset}</option>
                <option value="1">{t.regApSnAll}</option>
                <option value="2">{t.regApSnIssOutside}</option>
                <option value="3">{t.regApSnAllOutside}</option>
            </Select>
        </FormField>
    );
}

function RegimeFields({ form }: { form: SettingsForm }) {
    return (
        <>
            <FormField label={t.convenioLabel}>
                <Select
                    value={form.data.municipality_convenio}
                    onChange={(e) => form.setData('municipality_convenio', e.target.value)}
                >
                    <option value="desconhecido">{t.convenioUnknown}</option>
                    <option value="emissor_nacional">{t.convenioNacional}</option>
                    <option value="emissor_proprio">{t.convenioProprio}</option>
                </Select>
            </FormField>
            <FormField label={t.opSimpNacLabel}>
                <Select value={form.data.op_simp_nac} onChange={(e) => form.setData('op_simp_nac', e.target.value)}>
                    <option value="">{t.opSimpNacUnset}</option>
                    <option value="3">{t.opSimpNacYes}</option>
                    <option value="1">{t.opSimpNacNo}</option>
                </Select>
            </FormField>
            <SimplesApuracaoField form={form} />
            <FormField label={t.regEspTribLabel}>
                <Select value={form.data.reg_esp_trib} onChange={(e) => form.setData('reg_esp_trib', e.target.value)}>
                    <option value="0">{t.regEspNone}</option>
                    <option value="6">{t.regEspSup}</option>
                </Select>
            </FormField>
        </>
    );
}

function ServiceCodeFields({ form }: { form: SettingsForm }) {
    return (
        <>
            <FormField label={t.cTribNacLabel}>
                <Input
                    maxLength={6}
                    value={form.data.national_service_code}
                    onChange={(e) => form.setData('national_service_code', e.target.value)}
                />
            </FormField>
            <FormField label={t.cTribMunLabel}>
                <Input
                    value={form.data.municipal_service_code}
                    onChange={(e) => form.setData('municipal_service_code', e.target.value)}
                />
            </FormField>
            <FormField label={t.nbsLabel}>
                <Input
                    maxLength={9}
                    value={form.data.nbs_code}
                    onChange={(e) => form.setData('nbs_code', e.target.value)}
                />
            </FormField>
        </>
    );
}

function IssAndSeriesFields({ form }: { form: SettingsForm }) {
    return (
        <>
            <FormField label={t.issRateLabel}>
                <Input
                    type="number"
                    min="0"
                    max="10"
                    step="0.01"
                    value={form.data.iss_rate_percent}
                    onChange={(e) => form.setData('iss_rate_percent', e.target.value)}
                />
            </FormField>
            <FormField label={t.dpsSeriesLabel}>
                <Input
                    maxLength={5}
                    value={form.data.dps_series}
                    onChange={(e) => form.setData('dps_series', e.target.value)}
                />
            </FormField>
        </>
    );
}

function EmitterConfirmChecks({ form }: { form: SettingsForm }) {
    return (
        <>
            {form.data.op_simp_nac === '1' && (
                <label className="flex items-center gap-3 text-sm text-foreground-muted">
                    <input
                        className={checkbox}
                        type="checkbox"
                        checked={form.data.formerly_simples_migrated}
                        onChange={(e) => form.setData('formerly_simples_migrated', e.target.checked)}
                    />
                    {t.formerlySimplesLabel}
                </label>
            )}
            {form.data.environment === 'producao' && (
                <label className="flex items-center gap-3 text-sm text-warning-emphasis">
                    <input
                        className={checkbox}
                        type="checkbox"
                        checked={form.data.confirm_production}
                        onChange={(e) => form.setData('confirm_production', e.target.checked)}
                    />
                    {t.confirmProduction}
                </label>
            )}
        </>
    );
}

function EmitterSettingsForm({ settings }: { settings: FirmNfseSettings }) {
    const form = useSettingsForm(settings);
    function submit(event: FormEvent) {
        event.preventDefault();
        form.patch('/erp/financeiro/faturamento/nfse/configuracoes', {
            preserveScroll: true,
            preserveState: 'errors',
        });
    }
    return (
        <form className="grid gap-4" onSubmit={submit}>
            <label className="flex items-center gap-3 text-sm font-medium text-foreground">
                <input
                    className={checkbox}
                    type="checkbox"
                    checked={form.data.enabled}
                    onChange={(e) => form.setData('enabled', e.target.checked)}
                />
                {t.enabledLabel}
            </label>
            <div className="grid gap-4 sm:grid-cols-2">
                <LocationCoreFields form={form} />
                <RegimeFields form={form} />
                <ServiceCodeFields form={form} />
                <IssAndSeriesFields form={form} />
            </div>
            <EmitterConfirmChecks form={form} />
            <Button type="submit" variant="secondary" className="justify-self-start" disabled={form.processing}>
                {t.saveSettings}
            </Button>
        </form>
    );
}

function RouteBanner({ route }: { route: ProviderRoute }) {
    const tone = route.kind === 'resolved' ? 'text-foreground' : 'text-warning-emphasis';
    return (
        <div role="status" className="rounded-control border border-border bg-surface-subtle p-3 text-sm">
            <p className="font-semibold text-foreground">{t.routeLabel}</p>
            <p className={`mt-1 text-xs ${tone}`}>{route.reason}</p>
        </div>
    );
}

export function NfseSettingsCard({ settings, route, certCustodyEnabled, certificates }: Props) {
    return (
        <Card as="section" className="grid gap-4 p-4 sm:p-6" aria-labelledby="nfse-settings-title">
            <div className="flex flex-wrap items-start justify-between gap-2">
                <div>
                    <CardTitle as="h2" id="nfse-settings-title">
                        {t.sectionTitle}
                    </CardTitle>
                    <CardDescription>{t.sectionDescription}</CardDescription>
                </div>
                <Badge tone={settings.enabled ? 'success' : 'neutral'}>
                    {settings.enabled
                        ? settings.environment === 'producao'
                            ? 'Ativa · Produção'
                            : 'Ativa · Homologação'
                        : 'Desativada'}
                </Badge>
            </div>
            <RouteBanner route={route} />
            <details className="grid gap-4">
                <summary className="cursor-pointer text-sm font-medium text-primary">{t.toggleSummary}</summary>
                <div className="mt-4 grid gap-6">
                    <EmitterSettingsForm settings={settings} />
                    <div className="grid gap-3 border-t border-border pt-4">
                        <h3 className="text-base font-semibold text-foreground">{t.certTitle}</h3>
                        <p className="text-sm text-foreground-muted">{t.certNote}</p>
                        <CertOptInForm enabled={certCustodyEnabled} />
                        {certCustodyEnabled && <CertUploadForm />}
                        <CertList certificates={certificates} />
                    </div>
                </div>
            </details>
        </Card>
    );
}
