import { useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { invoicingText as text } from '../../../i18n/invoicing';
import { Badge, Button, Card, CardDescription, CardTitle, FormField, Input, Select } from '../../ui';
import type { FirmCertificateSummary, FirmNfseSettings, ProviderRoute } from './invoicing-types';
import { FormErrorsList, NfseCertCustodySection } from './NfseCertCustodySection';

const checkbox = 'ax-focus-ring size-5 accent-primary';
const t = text.nfse;
const SAO_PAULO_IBGE = '3550308';
const percent = (bps: number | null) => (bps === null ? '' : (bps / 100).toFixed(2));

type Props = {
    settings: FirmNfseSettings;
    route: ProviderRoute;
    certCustodyEnabled: boolean;
    certificates: FirmCertificateSummary[];
};

function useSettingsForm(settings: FirmNfseSettings) {
    return useForm({
        enabled: settings.enabled,
        environment: settings.environment,
        // M4: production confirmation checkbox NEVER arrives pre-ticked.
        confirm_production: false,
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
        ibscbs_c_ind_op: settings.ibscbs_c_ind_op ?? '',
        ibscbs_cst: settings.ibscbs_cst ?? '',
        ibscbs_c_class_trib: settings.ibscbs_c_class_trib ?? '',
        iss_rate_percent: percent(settings.iss_rate_bps),
        rps_taxation: settings.rps_taxation ?? '',
        own_pis_rate_percent: percent(settings.own_pis_rate_bps),
        own_cofins_rate_percent: percent(settings.own_cofins_rate_bps),
        dps_series: settings.dps_series ?? '',
        next_dps_number: settings.next_dps_number,
    });
}

type SettingsForm = ReturnType<typeof useSettingsForm>;

function LocationCoreFields({ form }: { form: SettingsForm }) {
    return (
        <>
            <FormField label={t.environmentLabel} error={form.errors.environment}>
                <Select
                    value={form.data.environment}
                    onChange={(e) => {
                        form.setData('environment', e.target.value as 'homologacao' | 'producao');
                        form.setData('confirm_production', false);
                    }}
                >
                    <option value="homologacao">{t.envHomologacao}</option>
                    <option value="producao">{t.envProducao}</option>
                </Select>
            </FormField>
            <FormField label={t.cnpjLabel} error={form.errors.cnpj}>
                <Input value={form.data.cnpj} onChange={(e) => form.setData('cnpj', e.target.value)} />
            </FormField>
            <FormField label={t.imLabel} error={form.errors.municipal_registration}>
                <Input
                    value={form.data.municipal_registration}
                    onChange={(e) => form.setData('municipal_registration', e.target.value)}
                />
            </FormField>
            <FormField label={t.ibgeLabel} error={form.errors.municipality_ibge}>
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
        <FormField label={t.regApTribSnLabel} error={form.errors.reg_ap_trib_sn}>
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
            <FormField label={t.convenioLabel} error={form.errors.municipality_convenio}>
                <Select
                    value={form.data.municipality_convenio}
                    onChange={(e) =>
                        form.setData(
                            'municipality_convenio',
                            e.target.value as 'desconhecido' | 'emissor_nacional' | 'emissor_proprio',
                        )
                    }
                >
                    <option value="desconhecido">{t.convenioUnknown}</option>
                    <option value="emissor_nacional">{t.convenioNacional}</option>
                    <option value="emissor_proprio">{t.convenioProprio}</option>
                </Select>
            </FormField>
            <FormField label={t.opSimpNacLabel} error={form.errors.op_simp_nac}>
                <Select value={form.data.op_simp_nac} onChange={(e) => form.setData('op_simp_nac', e.target.value)}>
                    <option value="">{t.opSimpNacUnset}</option>
                    <option value="3">{t.opSimpNacYes}</option>
                    <option value="1">{t.opSimpNacNo}</option>
                </Select>
            </FormField>
            <SimplesApuracaoField form={form} />
            <FormField label={t.regEspTribLabel} error={form.errors.reg_esp_trib}>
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
            <FormField label={t.cTribNacLabel} error={form.errors.national_service_code}>
                <Input
                    maxLength={6}
                    value={form.data.national_service_code}
                    onChange={(e) => form.setData('national_service_code', e.target.value)}
                />
            </FormField>
            <FormField label={t.cTribMunLabel} error={form.errors.municipal_service_code}>
                <Input
                    value={form.data.municipal_service_code}
                    onChange={(e) => form.setData('municipal_service_code', e.target.value)}
                />
            </FormField>
            <FormField label={t.nbsLabel} error={form.errors.nbs_code}>
                <Input
                    maxLength={9}
                    value={form.data.nbs_code}
                    onChange={(e) => form.setData('nbs_code', e.target.value)}
                />
            </FormField>
        </>
    );
}

function IbsCbsFields({ form }: { form: SettingsForm }) {
    return (
        <>
            <p className="text-xs text-foreground-muted sm:col-span-2">{t.ibscbsSectionNote}</p>
            <FormField label={t.ibscbsCIndOpLabel} error={form.errors.ibscbs_c_ind_op}>
                <Input
                    maxLength={6}
                    value={form.data.ibscbs_c_ind_op}
                    onChange={(e) => form.setData('ibscbs_c_ind_op', e.target.value)}
                />
            </FormField>
            <FormField label={t.ibscbsCstLabel} error={form.errors.ibscbs_cst}>
                <Input
                    maxLength={3}
                    value={form.data.ibscbs_cst}
                    onChange={(e) => form.setData('ibscbs_cst', e.target.value)}
                />
            </FormField>
            <FormField label={t.ibscbsCClassTribLabel} error={form.errors.ibscbs_c_class_trib}>
                <Input
                    maxLength={6}
                    value={form.data.ibscbs_c_class_trib}
                    onChange={(e) => form.setData('ibscbs_c_class_trib', e.target.value)}
                />
            </FormField>
        </>
    );
}

function IssAndSeriesFields({ form }: { form: SettingsForm }) {
    const errors = form.errors as Record<string, string | undefined>;
    return (
        <>
            <FormField label={t.issRateLabel} error={errors.iss_rate_percent ?? errors.iss_rate_bps}>
                <Input
                    type="number"
                    min="0"
                    max="9.99"
                    step="0.01"
                    value={form.data.iss_rate_percent}
                    onChange={(e) => form.setData('iss_rate_percent', e.target.value)}
                />
            </FormField>
            <FormField label={t.dpsSeriesLabel} error={form.errors.dps_series}>
                <Input
                    maxLength={5}
                    value={form.data.dps_series}
                    onChange={(e) => form.setData('dps_series', e.target.value)}
                />
            </FormField>
            <FormField label={t.nextDpsNumberLabel} error={form.errors.next_dps_number}>
                <Input
                    type="number"
                    min="1"
                    step="1"
                    value={String(form.data.next_dps_number)}
                    onChange={(e) => form.setData('next_dps_number', Number(e.target.value) || 1)}
                />
            </FormField>
        </>
    );
}

/** The firm issues through the city itself: outside Simples in São Paulo, unless it left Simples recently. */
function issuesThroughSaoPaulo(data: SettingsForm['data']) {
    return data.op_simp_nac === '1' && data.municipality_ibge === SAO_PAULO_IBGE && !data.formerly_simples_migrated;
}

function SaoPauloTaxFields({ form }: { form: SettingsForm }) {
    const rates = [
        { key: 'own_pis_rate_percent', label: t.ownPisLabel },
        { key: 'own_cofins_rate_percent', label: t.ownCofinsLabel },
    ] as const;
    return (
        <>
            <p className="text-xs text-foreground-muted sm:col-span-2">{t.cityTaxNote}</p>
            <FormField label={t.rpsTaxationLabel} error={form.errors.rps_taxation}>
                <Select value={form.data.rps_taxation} onChange={(e) => form.setData('rps_taxation', e.target.value)}>
                    <option value="">{t.rpsTaxationUnset}</option>
                    <option value="T">{t.rpsTaxationInCity}</option>
                </Select>
            </FormField>
            {rates.map(({ key, label }) => (
                <FormField key={key} label={label} error={form.errors[key]}>
                    <Input
                        type="number"
                        min="0"
                        max="9.99"
                        step="0.01"
                        value={form.data[key]}
                        onChange={(e) => form.setData(key, e.target.value)}
                    />
                </FormField>
            ))}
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
            onSuccess: () => form.setData('confirm_production', false),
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
                {form.data.op_simp_nac === '1' && <IbsCbsFields form={form} />}
                <IssAndSeriesFields form={form} />
                {issuesThroughSaoPaulo(form.data) && <SaoPauloTaxFields form={form} />}
            </div>
            <EmitterConfirmChecks form={form} />
            <FormErrorsList errors={form.errors} />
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
                            : 'Ativa · Homologação (sem valor fiscal)'
                        : 'Desativada'}
                </Badge>
            </div>
            <RouteBanner route={route} />
            <details className="grid gap-4">
                <summary className="cursor-pointer text-sm font-medium text-primary">{t.toggleSummary}</summary>
                <div className="mt-4 grid gap-6">
                    <EmitterSettingsForm settings={settings} />
                    <NfseCertCustodySection certCustodyEnabled={certCustodyEnabled} certificates={certificates} />
                </div>
            </details>
        </Card>
    );
}
