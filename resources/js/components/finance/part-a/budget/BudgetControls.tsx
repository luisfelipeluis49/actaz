import { type InertiaFormProps, useForm } from '@inertiajs/react';
import { type FormEvent, useState } from 'react';

import { Button, Card, FormField, Input, Select } from '../../../ui';
import { bind } from '../../part-b/forms/bind';
import { onRequestFailure } from '../../part-b/request-failure';
import { FieldError } from '../shared';
import type { Flight } from './useBudgetSave';

/** GET form that opens another budget year (`year` query parameter). */
export function BudgetYearForm({ year }: { year: number }) {
    return (
        <form action="/erp/financeiro/orcamento" method="get" className="flex flex-wrap items-end gap-4">
            <FormField id="budget-year" label="Ano do orçamento">
                <Input name="year" type="number" min="1900" max="2200" required defaultValue={year} />
            </FormField>
            <Button type="submit" variant="secondary">
                Abrir ano
            </Button>
        </form>
    );
}

type CopyProps = {
    year: number;
    budgets: { id: number; year: number }[];
    /** Shared with the grid: one save or copy at a time. */
    flight: Flight;
};

type CopyData = { from_year: string; to_year: string; adjustment_percent: string };
type CopyForm = InertiaFormProps<CopyData>;

const COPY_FAILED = 'Não foi possível falar com o servidor. Tente copiar de novo.';

/** The year offered as the source: the one before, else another one, else the only one there is. */
function defaultSource(budgets: CopyProps['budgets'], year: number) {
    const found =
        budgets.find((budget) => budget.year === year - 1) ??
        budgets.find((budget) => budget.year !== year) ??
        budgets[0];
    return String(found?.year ?? '');
}

function useCopy({ year, budgets, flight }: CopyProps) {
    const form = useForm<CopyData>({ from_year: '', to_year: String(year), adjustment_percent: '0' });
    const [failed, setFailed] = useState(false);
    /* Empty until chosen, so it always is the year the list shows. */
    const source = form.data.from_year || defaultSource(budgets, year);
    const submit = (event: FormEvent) => {
        event.preventDefault();
        void flight.run((done) => {
            setFailed(false);
            form.clearErrors();
            form.transform(
                (data) =>
                    ({
                        from_year: Number(source),
                        to_year: Number(data.to_year),
                        adjustment_bps: Math.round(Number(data.adjustment_percent) * 100),
                    }) as unknown as CopyData,
            );
            form.post('/erp/financeiro/orcamento/copias', {
                /* The grid holds its own values, so a successful copy starts the page over. */
                preserveState: 'errors',
                ...onRequestFailure(() => setFailed(true)),
                onFinish: done,
            });
        });
    };
    return { form, source, submit, failed };
}

function CopyFields({ form, source, budgets }: { form: CopyForm; source: string; budgets: CopyProps['budgets'] }) {
    const errors = form.errors as Partial<Record<string, string>>;
    return (
        <>
            <FormField id="budget-from-year" label="Copiar orçamento do ano" error={errors.from_year}>
                <Select name="from_year" {...bind(form, 'from_year')} value={source}>
                    {budgets.map((budget) => (
                        <option key={budget.id} value={budget.year}>
                            {budget.year}
                        </option>
                    ))}
                </Select>
            </FormField>
            <FormField id="budget-to-year" label="Para o ano" error={errors.to_year}>
                <Input name="to_year" type="number" min="1900" max="2200" {...bind(form, 'to_year')} />
            </FormField>
            <FormField
                id="budget-adjustment"
                label="Ajuste (%)"
                hint="Arredondado metade para cima em cada valor mensal."
                error={errors.adjustment_bps}
            >
                <Input name="adjustment_percent" type="number" step="0.01" {...bind(form, 'adjustment_percent')} />
            </FormField>
        </>
    );
}

/** Refusals that belong to none of the three fields. */
function looseCopyErrors(errors: Partial<Record<string, string>>) {
    const beside = ['from_year', 'to_year', 'adjustment_bps'];
    return Object.entries(errors)
        .filter(([name]) => !beside.includes(name))
        .map(([, message]) => message);
}

/** Copies a whole budget year with a percentage adjustment (managers only). */
export function BudgetCopyForm(props: CopyProps) {
    const { form, source, submit, failed } = useCopy(props);
    const loose = [...looseCopyErrors(form.errors), ...(failed ? [COPY_FAILED] : [])];
    return (
        <Card className="p-4">
            <form onSubmit={submit} className="flex flex-wrap items-start gap-4">
                <CopyFields form={form} source={source} budgets={props.budgets} />
                <Button
                    type="submit"
                    className="mt-6.5"
                    loading={form.processing}
                    loadingLabel="Copiando"
                    disabled={props.flight.sending && !form.processing}
                >
                    Copiar
                </Button>
                <FieldError message={loose.join(' ')} className="w-full" />
            </form>
        </Card>
    );
}
