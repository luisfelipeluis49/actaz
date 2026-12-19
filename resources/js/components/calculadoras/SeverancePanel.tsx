import { useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { calculatorsPtBR as t } from '../../i18n/calculadoras';
import { formatCurrencyBRL, formatDateBR } from '../../i18n/pt-BR';
import { Table, TableBody, TableCell, TableRow } from '../ui';
import { CalcForm, CalcInput, CalcSection, CalcSummary, NoteList } from './CalcUi';
import { type CalcResult, PAGE, type SeveranceData } from './types';

const s = t.severance;

function SeveranceItems({ data }: { data: SeveranceData }) {
    return (
        <Table caption={s.total} captionHidden>
            <TableBody>
                {data.items.map((item) => (
                    <TableRow key={item.key}>
                        <TableCell className="py-1.5">{s.items[item.key] ?? item.key}</TableCell>
                        <TableCell className="py-1.5 text-right text-foreground-muted tabular-nums">
                            {item.quantity} {s.units[item.unit] ?? item.unit}
                        </TableCell>
                        <TableCell className="py-1.5 text-right tabular-nums">
                            {formatCurrencyBRL(item.amount)}
                        </TableCell>
                    </TableRow>
                ))}
                <TableRow className="border-t border-border-strong font-semibold">
                    <TableCell className="py-2">{s.total}</TableCell>
                    <TableCell />
                    <TableCell className="py-2 text-right tabular-nums">{formatCurrencyBRL(data.total)}</TableCell>
                </TableRow>
            </TableBody>
        </Table>
    );
}

function SeveranceResult({ data }: { data: SeveranceData }) {
    return (
        <CalcSection title={s.total} id="calc-severance-result">
            <SeveranceItems data={data} />
            <CalcSummary
                rows={[
                    { label: s.projectedEnd, value: formatDateBR(data.projected_end) },
                    { label: s.fullYears, value: data.full_years },
                    { label: s.notice, value: `${data.notice_days} ${s.units.days}` },
                    { label: s.thirteenthMonths, value: data.thirteenth_months },
                    { label: s.vacationPeriod, value: formatDateBR(data.vacation_period_start) },
                    { label: s.vacationMonths, value: data.vacation_months },
                ]}
            />
            <p className="mt-4 mb-1 text-xs font-semibold text-foreground-muted">{s.assumptionsTitle}</p>
            <NoteList lines={s.assumptions} />
        </CalcSection>
    );
}

function SeveranceForm() {
    const form = useForm({ salary: '', admission: '', dismissal: '', fgts_balance: '' });
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(`${PAGE}/verbas-rescisorias`, { preserveScroll: true });
    };
    const bind = (key: keyof typeof form.data) => ({
        value: form.data[key],
        onChange: (e: { target: { value: string } }) => form.setData(key, e.target.value),
    });
    return (
        <CalcForm onSubmit={submit} processing={form.processing} submitLabel={s.submit}>
            <CalcInput id="calc-s-salary" label={s.salary} inputMode="decimal" required {...bind('salary')} />
            <CalcInput
                id="calc-s-fgts"
                label={s.fgts}
                hint={s.fgtsHint}
                inputMode="decimal"
                {...bind('fgts_balance')}
            />
            <CalcInput id="calc-s-admission" label={s.admission} type="date" required {...bind('admission')} />
            <CalcInput id="calc-s-dismissal" label={s.dismissal} type="date" required {...bind('dismissal')} />
        </CalcForm>
    );
}

export function SeverancePanel({ result }: { result: CalcResult | null }) {
    const data = result?.kind === 'severance' ? result.data : null;
    return (
        <div className="grid gap-6">
            <CalcSection title={s.title} id="calc-severance">
                <SeveranceForm />
            </CalcSection>
            {data && <SeveranceResult data={data} />}
        </div>
    );
}
