import { Form, Head, Link } from '@inertiajs/react';
import { AgreedFeeInfo } from '../../../components/finance/AgreedFeeInfo';
import { Notice } from '../../../components/finance/part-b/Notice';
import { Button, Card, FormField, Input, Select } from '../../../components/ui';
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

function BandOverrides({ bands, overrides }: { bands: Band[]; overrides: Override[] }) {
    return (
        <fieldset className="space-y-3">
            <legend className="font-semibold text-foreground">Tarifas contratadas por faixa (centavos por hora)</legend>
            {bands.map((band) => (
                <FormField key={band.id} label={band.name} aside={<AgreedFeeInfo />}>
                    <Input
                        className="h-12 text-base"
                        inputMode="numeric"
                        name={`overrides[${band.id}]`}
                        defaultValue={overrides.find((item) => item.rate_band_id === band.id)?.rate_cents ?? ''}
                    />
                </FormField>
            ))}
        </fieldset>
    );
}

function ModeFields({ config }: { config: Config }) {
    return (
        <>
            <FormField label="Modalidade">
                <Select
                    className="h-12 text-base"
                    name="billing_mode"
                    defaultValue={config?.billing_mode ?? 'por_hora'}
                    options={modeOptions}
                />
            </FormField>
            <FormField label="Tarifa blended (centavos por hora)" aside={<AgreedFeeInfo />}>
                <Input
                    className="h-12 text-base"
                    inputMode="numeric"
                    name="blended_rate_cents"
                    defaultValue={config?.blended_rate_cents ?? ''}
                />
            </FormField>
            <label className="flex min-h-12 items-center gap-2 text-sm text-foreground">
                <input
                    type="checkbox"
                    className="ax-focus-ring size-4 accent-primary"
                    name="mask_rates"
                    value="true"
                    defaultChecked={config?.mask_rates ?? false}
                />
                Mascarar tarifas individuais no relatório do cliente
            </label>
        </>
    );
}

function ConfigForm({ legal_case, config, bands, overrides }: Omit<Props, 'firm' | 'warning'>) {
    return (
        <Card>
            <Form
                action={`/erp/horas/processos/${legal_case.id}/configuracao`}
                method="post"
                aria-label="Configurar cobrança do processo"
                className="space-y-5 p-5"
            >
                <ModeFields config={config} />
                <BandOverrides bands={bands} overrides={overrides} />
                <Button type="submit" size="lg">
                    Salvar configuração
                </Button>
            </Form>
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
                <ConfigForm legal_case={legal_case} config={config} bands={bands} overrides={overrides} />
            </div>
        </ErpLayout>
    );
}
