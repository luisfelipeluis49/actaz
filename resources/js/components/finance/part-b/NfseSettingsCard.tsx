import type { FormEvent } from 'react';

import { invoicingText as text } from '../../../i18n/invoicing';
import { Badge, Button, Card, CardDescription, CardTitle, FormField, Input, Select } from '../../ui';
import type { FirmCertificateSummary, FirmNfseSettings, ProviderRoute } from './invoicing-types';
import { FormErrorsList, NfseCertCustodySection } from './NfseCertCustodySection';
import { NfseTaxFields } from './NfseTaxFields';
import { type SettingsForm, useNfseSettingsForm } from './useNfseSettingsForm';

const checkbox = 'ax-focus-ring size-5 accent-primary';
const t = text.nfse;

type Props = {
    settings: FirmNfseSettings;
    route: ProviderRoute;
    certCustodyEnabled: boolean;
    certificates: FirmCertificateSummary[];
    /** First day of the rules ActaZ issues notes under, as `yyyy-MM-dd`. */
    rulesStart: string;
    /** Why no real note can be issued yet; `null` once the server allows it. */
    productionNotice: string | null;
};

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
                <Select
                    value={form.data.op_simp_nac}
                    onChange={(e) => {
                        form.setData('op_simp_nac', e.target.value);
                        if (e.target.value === '3') form.setData('reg_esp_trib', '0');
                    }}
                >
                    <option value="">{t.opSimpNacUnset}</option>
                    <option value="3">{t.opSimpNacYes}</option>
                    <option value="1">{t.opSimpNacNo}</option>
                </Select>
            </FormField>
            <SimplesApuracaoField form={form} />
            <FixedIssField form={form} />
        </>
    );
}

/* A law firm in Simples never pays fixed ISS; an old answer stays visible so it can be corrected. */
function FixedIssField({ form }: { form: SettingsForm }) {
    if (form.data.op_simp_nac === '3' && form.data.reg_esp_trib === '0') return null;
    return (
        <FormField label={t.regEspTribLabel} error={form.errors.reg_esp_trib}>
            <Select value={form.data.reg_esp_trib} onChange={(e) => form.setData('reg_esp_trib', e.target.value)}>
                <option value="0">{t.regEspNone}</option>
                <option value="6">{t.regEspSup}</option>
            </Select>
        </FormField>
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

function SeriesFields({ form }: { form: SettingsForm }) {
    return (
        <>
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

const savedRate = ({ iss_rate_bps: bps }: FirmNfseSettings) =>
    bps === null ? null : (bps / 100).toFixed(2).replace('.', ',');

function EmitterSettingsForm({ settings, rulesStart }: Pick<Props, 'settings' | 'rulesStart'>) {
    const form = useNfseSettingsForm(settings);
    function submit(event: FormEvent) {
        event.preventDefault();
        form.patch('/erp/financeiro/faturamento/nfse/configuracoes', {
            preserveScroll: true,
            preserveState: 'errors',
            onSuccess: () => {
                form.setData('confirm_production', false);
                form.setData('confirm_ibscbs_reduction', false);
            },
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
                <SeriesFields form={form} />
                <NfseTaxFields form={form} settings={settings} rulesStart={rulesStart} />
            </div>
            <p className="text-sm text-foreground-muted">{t.issRateLine(savedRate(settings))}</p>
            <EmitterConfirmChecks form={form} />
            <FormErrorsList errors={form.errors} />
            <Button type="submit" variant="secondary" className="justify-self-start" disabled={form.processing}>
                {t.saveSettings}
            </Button>
        </form>
    );
}

function RouteBanner({ route, productionNotice }: Pick<Props, 'route' | 'productionNotice'>) {
    const tone = route.kind === 'resolved' ? 'text-foreground' : 'text-warning-emphasis';
    return (
        <div role="status" className="rounded-control border border-border bg-surface-subtle p-3 text-sm">
            <p className="font-semibold text-foreground">{t.routeLabel}</p>
            <p className={`mt-1 text-xs ${tone}`}>{route.reason}</p>
            {productionNotice && <p className="mt-1 text-xs text-foreground">{productionNotice}</p>}
        </div>
    );
}

export function NfseSettingsCard({
    settings,
    route,
    certCustodyEnabled,
    certificates,
    rulesStart,
    productionNotice,
}: Props) {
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
            <RouteBanner route={route} productionNotice={productionNotice} />
            <details className="grid gap-4">
                <summary className="cursor-pointer text-sm font-medium text-primary">{t.toggleSummary}</summary>
                <div className="mt-4 grid gap-6">
                    <EmitterSettingsForm settings={settings} rulesStart={rulesStart} />
                    <NfseCertCustodySection certCustodyEnabled={certCustodyEnabled} certificates={certificates} />
                </div>
            </details>
        </Card>
    );
}
