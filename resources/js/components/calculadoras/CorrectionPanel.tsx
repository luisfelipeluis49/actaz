import { useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { calculatorsPtBR as t } from '../../i18n/calculadoras';
import { formatCurrencyBRL } from '../../i18n/pt-BR';
import { FormField, Select, Table, TableBody, TableCell, TableHead, TableHeaderCell, TableRow, Textarea } from '../ui';
import { CalcForm, CalcInput, CalcSection, CalcSummary, NoteList } from './CalcUi';
import { type CalcResult, type CorrectionData, monthLabel, PAGE, percentLabel } from './types';

const c = t.correction;

function CorrectionSteps({ data }: { data: CorrectionData }) {
    return (
        <Table caption={c.steps} captionHidden>
            <TableHead>
                <tr>
                    <TableHeaderCell>{c.month}</TableHeaderCell>
                    <TableHeaderCell>{c.index}</TableHeaderCell>
                    <TableHeaderCell className="text-right">{c.before}</TableHeaderCell>
                    <TableHeaderCell className="text-right">{c.after}</TableHeaderCell>
                </tr>
            </TableHead>
            <TableBody>
                {data.steps.map((step) => (
                    <TableRow key={`${step.year}-${step.month}`}>
                        <TableCell className="py-1.5 tabular-nums">{monthLabel(step.year, step.month)}</TableCell>
                        <TableCell className="py-1.5 tabular-nums">{percentLabel(step.rate_ppm)}</TableCell>
                        <TableCell className="py-1.5 text-right tabular-nums">
                            {formatCurrencyBRL(step.before)}
                        </TableCell>
                        <TableCell className="py-1.5 text-right tabular-nums">
                            {formatCurrencyBRL(step.after)}
                        </TableCell>
                    </TableRow>
                ))}
            </TableBody>
        </Table>
    );
}

function CorrectionResult({ data }: { data: CorrectionData }) {
    return (
        <CalcSection title={c.steps} id="calc-correction-result">
            <CorrectionSteps data={data} />
            <CalcSummary
                rows={[
                    { label: c.corrected, value: formatCurrencyBRL(data.corrected) },
                    { label: c.correction, value: formatCurrencyBRL(data.correction) },
                    { label: c.days, value: data.days },
                    { label: c.interest, value: formatCurrencyBRL(data.interest) },
                    { label: c.total, value: formatCurrencyBRL(data.total), strong: true },
                ]}
            />
            <div className="mt-4">
                <NoteList lines={t.correctionAssumptions} />
            </div>
        </CalcSection>
    );
}

function useCorrectionForm() {
    const form = useForm({
        principal: '',
        start: '',
        end: '',
        indices: '',
        interest_rate: '0',
        interest_mode: 'simple',
    });
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(`${PAGE}/correcao`, { preserveScroll: true });
    };
    type Key = keyof typeof form.data;
    const bind = (key: Key) => ({
        value: form.data[key],
        onChange: (e: { target: { value: string } }) => form.setData(key, e.target.value),
    });
    return { form, submit, bind };
}

function CorrectionForm() {
    const { form, submit, bind } = useCorrectionForm();
    return (
        <CalcForm onSubmit={submit} processing={form.processing} submitLabel={c.submit}>
            <CalcInput id="calc-c-principal" label={c.principal} inputMode="decimal" required {...bind('principal')} />
            <div className="grid grid-cols-2 gap-3">
                <CalcInput id="calc-c-start" label={c.start} type="date" required {...bind('start')} />
                <CalcInput id="calc-c-end" label={c.end} type="date" required {...bind('end')} />
            </div>
            <FormField id="calc-c-indices" label={c.indices} hint={c.indicesHint}>
                <Textarea rows={6} className="font-mono" {...bind('indices')} />
            </FormField>
            <div className="grid gap-3">
                <CalcInput id="calc-c-rate" label={c.interestRate} inputMode="decimal" {...bind('interest_rate')} />
                <FormField id="calc-c-mode" label={c.interestMode}>
                    <Select {...bind('interest_mode')}>
                        <option value="simple">{c.simple}</option>
                        <option value="compound">{c.compound}</option>
                    </Select>
                </FormField>
            </div>
        </CalcForm>
    );
}

export function CorrectionPanel({ result }: { result: CalcResult | null }) {
    const data = result?.kind === 'correction' ? result.data : null;
    return (
        <div className="grid gap-6">
            <CalcSection title={c.title} id="calc-correction">
                <CorrectionForm />
            </CalcSection>
            {data && <CorrectionResult data={data} />}
        </div>
    );
}
