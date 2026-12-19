import { useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { calculatorsPtBR as t } from '../../i18n/calculadoras';
import { formatCurrencyBRL } from '../../i18n/pt-BR';
import { FormField, Select, Table, TableBody, TableCell, TableHead, TableHeaderCell, TableRow } from '../ui';
import { CalcForm, CalcInput, CalcSection, CalcSummary } from './CalcUi';
import { type CalcResult, type InstallmentData, PAGE } from './types';

const i = t.installments;
const money = 'py-1.5 text-right tabular-nums';

function InstallmentTable({ data }: { data: InstallmentData }) {
    return (
        <Table caption={i.title} captionHidden stickyHeader wrapperClassName="max-h-96">
            <TableHead>
                <tr>
                    <TableHeaderCell>{i.number}</TableHeaderCell>
                    <TableHeaderCell className="text-right">{i.instalment}</TableHeaderCell>
                    <TableHeaderCell className="text-right">{i.interest}</TableHeaderCell>
                    <TableHeaderCell className="text-right">{i.amortization}</TableHeaderCell>
                    <TableHeaderCell className="text-right">{i.balance}</TableHeaderCell>
                </tr>
            </TableHead>
            <TableBody>
                {data.rows.map((row) => (
                    <TableRow key={row.number}>
                        <TableCell className="py-1.5 tabular-nums">{row.number}</TableCell>
                        <TableCell className={money}>{formatCurrencyBRL(row.instalment)}</TableCell>
                        <TableCell className={money}>{formatCurrencyBRL(row.interest)}</TableCell>
                        <TableCell className={money}>{formatCurrencyBRL(row.amortization)}</TableCell>
                        <TableCell className={money}>{formatCurrencyBRL(row.balance)}</TableCell>
                    </TableRow>
                ))}
            </TableBody>
        </Table>
    );
}

function InstallmentForm() {
    const form = useForm({ principal: '', months: '', rate: '0', system: 'price' });
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(`${PAGE}/parcelas`, { preserveScroll: true });
    };
    const bind = (key: keyof typeof form.data) => ({
        value: form.data[key],
        onChange: (e: { target: { value: string } }) => form.setData(key, e.target.value),
    });
    return (
        <CalcForm onSubmit={submit} processing={form.processing} submitLabel={i.submit}>
            <CalcInput id="calc-i-principal" label={i.principal} inputMode="decimal" required {...bind('principal')} />
            <div className="grid grid-cols-2 gap-3">
                <CalcInput id="calc-i-months" label={i.months} inputMode="numeric" required {...bind('months')} />
                <CalcInput id="calc-i-rate" label={i.rate} inputMode="decimal" {...bind('rate')} />
            </div>
            <FormField id="calc-i-system" label={i.system}>
                <Select {...bind('system')}>
                    <option value="price">{i.price}</option>
                    <option value="sac">{i.sac}</option>
                </Select>
            </FormField>
        </CalcForm>
    );
}

export function InstallmentPanel({ result }: { result: CalcResult | null }) {
    const data = result?.kind === 'installments' ? result.data : null;
    return (
        <div className="grid gap-6">
            <CalcSection title={i.title} id="calc-installments">
                <InstallmentForm />
            </CalcSection>
            {data && (
                <CalcSection title={i.title} id="calc-installments-result">
                    <InstallmentTable data={data} />
                    <CalcSummary
                        rows={[
                            { label: i.totalPaid, value: formatCurrencyBRL(data.total_paid) },
                            { label: i.totalInterest, value: formatCurrencyBRL(data.total_interest) },
                        ]}
                    />
                    <p className="mt-2 text-xs text-foreground-muted">{i.assumptions[data.system]}</p>
                </CalcSection>
            )}
        </div>
    );
}
