import { useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { calculatorsPtBR as t } from '../../i18n/calculadoras';
import { formatCurrencyBRL } from '../../i18n/pt-BR';
import { CalcForm, CalcInput, CalcSection } from './CalcUi';
import { type CalcResult, PAGE, percentLabel } from './types';

function FeeForm() {
    const form = useForm({ base: '', percent: '' });
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(`${PAGE}/honorarios`, { preserveScroll: true });
    };
    return (
        <CalcForm onSubmit={submit} processing={form.processing} submitLabel={t.fee.submit}>
            <CalcInput
                id="calc-f-base"
                label={t.fee.base}
                inputMode="decimal"
                required
                value={form.data.base}
                onChange={(e) => form.setData('base', e.target.value)}
            />
            <CalcInput
                id="calc-f-percent"
                label={t.fee.percent}
                inputMode="decimal"
                required
                value={form.data.percent}
                onChange={(e) => form.setData('percent', e.target.value)}
            />
        </CalcForm>
    );
}

export function FeePanel({ result }: { result: CalcResult | null }) {
    const data = result?.kind === 'fee' ? result.data : null;
    return (
        <div className="grid gap-6">
            <CalcSection title={t.fee.title} id="calc-fee">
                <FeeForm />
            </CalcSection>
            {data && (
                <CalcSection title={t.fee.result} id="calc-fee-result">
                    <p className="font-serif text-2xl text-foreground tabular-nums">{formatCurrencyBRL(data.fee)}</p>
                    <p className="mt-1 text-sm text-foreground-muted tabular-nums">
                        {formatCurrencyBRL(data.base)} × {percentLabel(data.percent_ppm)}
                    </p>
                    <p className="mt-2 text-xs text-foreground-muted">{t.fee.formula}</p>
                </CalcSection>
            )}
        </div>
    );
}
