import { Form, Head } from '@inertiajs/react';
import ErpLayout from '../../../layouts/ErpLayout';
import { billingModeLabels } from '../../../i18n/timesheets';

type Band = { id: number; code: string; name: string };
type Case = { id: number; title: string };
type Config = { billing_mode?: string; blended_rate_cents?: string | null; mask_rates?: boolean } | null;
type Override = { rate_band_id: number; rate_cents: string };

export default function BillingConfig({
    firm,
    legal_case,
    config,
    bands,
    overrides,
    warning,
}: {
    firm: { name: string };
    legal_case: Case;
    config: Config;
    bands: Band[];
    overrides: Override[];
    warning: boolean;
}) {
    return (
        <ErpLayout firmName={firm.name} title="Cobrança do processo" compact>
            <Head title="Cobrança do processo" />
            <main className="mx-auto w-full max-w-3xl space-y-5 p-4 sm:p-6">
                <h1 className="text-2xl font-semibold">Cobrança: {legal_case.title}</h1>
                {warning && (
                    <p role="status" className="rounded border border-amber-500 bg-amber-50 p-3 text-amber-950">
                        Atenção: há mais de uma tarifa contratada. O relatório mascarado deve mostrar subtotais por
                        faixa.
                    </p>
                )}
                <Form
                    action={`/erp/horas/processos/${legal_case.id}/configuracao`}
                    method="post"
                    aria-label="Configurar cobrança do processo"
                    className="space-y-5 rounded-lg border bg-white p-5"
                >
                    <label className="block text-sm font-medium">
                        Modalidade
                        <select
                            className="mt-1 block min-h-12 w-full rounded border p-2 text-base"
                            name="billing_mode"
                            defaultValue={config?.billing_mode ?? 'por_hora'}
                        >
                            {Object.entries(billingModeLabels).map(([value, label]) => (
                                <option key={value} value={value}>
                                    {label}
                                </option>
                            ))}
                        </select>
                    </label>
                    <label className="block text-sm font-medium">
                        Tarifa blended (centavos por hora)
                        <input
                            className="mt-1 block min-h-12 w-full rounded border p-2 text-base"
                            inputMode="numeric"
                            name="blended_rate_cents"
                            defaultValue={config?.blended_rate_cents ?? ''}
                        />
                    </label>
                    <label className="flex min-h-12 items-center gap-2 text-sm">
                        <input
                            type="checkbox"
                            name="mask_rates"
                            value="true"
                            defaultChecked={config?.mask_rates ?? false}
                        />
                        Mascarar tarifas individuais no relatório do cliente
                    </label>
                    <fieldset className="space-y-3">
                        <legend className="font-semibold">Tarifas contratadas por faixa (centavos por hora)</legend>
                        {bands.map((band) => (
                            <label key={band.id} className="block text-sm">
                                {band.name}
                                <input
                                    className="mt-1 block min-h-12 w-full rounded border p-2 text-base"
                                    inputMode="numeric"
                                    name={`overrides[${band.id}]`}
                                    defaultValue={
                                        overrides.find((item) => item.rate_band_id === band.id)?.rate_cents ?? ''
                                    }
                                />
                            </label>
                        ))}
                    </fieldset>
                    <button className="min-h-12 rounded bg-blue-700 px-4 py-2 font-semibold text-white">
                        Salvar configuração
                    </button>
                </Form>
            </main>
        </ErpLayout>
    );
}
