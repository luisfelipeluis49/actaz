import { Head, Link, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { groupedCentsInput } from '../../../components/finance/part-b/money';
import { Notice } from '../../../components/finance/part-b/Notice';
import { RateField } from '../../../components/timesheets/RateField';
import { Button, Card, FormField, Select } from '../../../components/ui';
import ErpLayout from '../../../layouts/ErpLayout';
import { billingModeLabels } from '../../../i18n/timesheets';

type Band = { id: number; code: string; name: string };
type Case = { id: number; title: string };
type Config = { billing_mode?: string; blended_rate_cents?: string | null; mask_rates?: boolean } | null;
type Override = { rate_band_id: number; rate_cents: string };

type Props = {
    firm: { name: string };
    legal_case: Case;
    config: Config;
    bands: Band[];
    overrides: Override[];
    warning: boolean;
};

const modeOptions = Object.entries(billingModeLabels).map(([value, label]) => ({ value, label }));

const rateText = (cents?: string | null) => (cents ? groupedCentsInput(cents) : '');

/** People write reais; the server keeps cents. A band without its own rate is empty. */
function useConfigForm({ config, bands, overrides }: Pick<Props, 'config' | 'bands' | 'overrides'>) {
    const cents = new Map(overrides.map((item) => [item.rate_band_id, item.rate_cents]));
    return useForm({
        billing_mode: config?.billing_mode ?? 'por_hora',
        blended_rate_brl: rateText(config?.blended_rate_cents),
        mask_rates: config?.mask_rates ?? false,
        overrides_brl: Object.fromEntries(bands.map(({ id }) => [String(id), rateText(cents.get(id))])),
    });
}

type ConfigForm = ReturnType<typeof useConfigForm>;

function BandOverrides({ bands, form }: { bands: Band[]; form: ConfigForm }) {
    const { overrides_brl: typed } = form.data;
    const errors: Record<string, string | undefined> = form.errors;
    return (
        <fieldset className="space-y-3">
            <legend className="font-semibold text-foreground">Tarifas contratadas por faixa (R$ por hora)</legend>
            {bands.map(({ id, name }) => (
                <RateField
                    key={id}
                    className="h-12 text-base"
                    label={name}
                    value={typed[id]}
                    onChange={(rate) => form.setData('overrides_brl', { ...typed, [id]: rate })}
                    error={errors[`overrides_brl.${id}`]}
                />
            ))}
        </fieldset>
    );
}

function ModeFields({ form }: { form: ConfigForm }) {
    return (
        <>
            <FormField label="Modalidade" error={form.errors.billing_mode}>
                <Select
                    className="h-12 text-base"
                    value={form.data.billing_mode}
                    onChange={(event) => form.setData('billing_mode', event.target.value)}
                    options={modeOptions}
                />
            </FormField>
            <RateField
                className="h-12 text-base"
                label="Tarifa única (R$ por hora)"
                hint="A mesma tarifa para todas as pessoas. Vale só na modalidade Tarifa única."
                value={form.data.blended_rate_brl}
                onChange={(rate) => form.setData('blended_rate_brl', rate)}
                error={form.errors.blended_rate_brl}
            />
            <label className="flex min-h-12 items-center gap-2 text-sm text-foreground">
                <input
                    type="checkbox"
                    className="ax-focus-ring size-4 accent-primary"
                    checked={form.data.mask_rates}
                    onChange={(event) => form.setData('mask_rates', event.target.checked)}
                />
                Mascarar tarifas individuais no relatório do cliente
            </label>
        </>
    );
}

function ConfigCard({ legal_case, bands, ...stored }: Omit<Props, 'firm' | 'warning'>) {
    const form = useConfigForm({ bands, ...stored });
    const save = (event: FormEvent) => {
        event.preventDefault();
        form.post(`/erp/horas/processos/${legal_case.id}/configuracao`);
    };
    return (
        <Card>
            <form onSubmit={save} aria-label="Configurar cobrança do processo" className="space-y-5 p-5">
                <ModeFields form={form} />
                <BandOverrides bands={bands} form={form} />
                <Button type="submit" size="lg" disabled={form.processing}>
                    Salvar configuração
                </Button>
            </form>
        </Card>
    );
}

export default function BillingConfig({ firm, legal_case, config, bands, overrides, warning }: Props) {
    const back = (
        <Link
            className="ax-focus-ring rounded-control underline underline-offset-4"
            href={`/erp/juridico/cases/${legal_case.id}`}
        >
            ← Voltar ao processo
        </Link>
    );
    return (
        <ErpLayout firmName={firm.name} title={`Cobrança: ${legal_case.title}`} lead={back}>
            <Head title="Cobrança do processo" />
            <div className="max-w-3xl space-y-5">
                {warning && (
                    <Notice role="status" tone="warning">
                        Atenção: há mais de uma tarifa contratada. O relatório mascarado deve mostrar subtotais por
                        faixa.
                    </Notice>
                )}
                <ConfigCard legal_case={legal_case} config={config} bands={bands} overrides={overrides} />
            </div>
        </ErpLayout>
    );
}
