import { useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { Button, Card, FormField, Input, Select } from '@/components/ui';

import { outcomeLabels, outcomeOptions, outcomeText as t } from '../../i18n/jurimetria';
import { formatIsoDateBR } from '../../i18n/cases';

export interface CaseOutcomeView {
    outcome: string | null;
    outcome_at: string | null;
    outcome_amount: string | null;
    revision: number;
}

type OutcomeData = { revision: number; outcome: string; outcome_at: string; outcome_amount: string };

function Term({ label, children, strong }: { label: string; children: string; strong?: boolean }) {
    return (
        <div>
            <dt className="text-xs font-medium tracking-wider text-foreground-muted uppercase">{label}</dt>
            <dd className={`mt-1 text-sm text-foreground tabular-nums ${strong ? 'font-semibold' : ''}`}>{children}</dd>
        </div>
    );
}

function OutcomeSummary({ legalCase }: { legalCase: CaseOutcomeView }) {
    if (!legalCase.outcome) return <p className="mb-4 text-sm text-foreground-muted">{t.none}</p>;
    return (
        <dl className="mb-4 grid gap-3 sm:grid-cols-3">
            <Term label={t.outcome} strong>
                {outcomeLabels[legalCase.outcome] ?? legalCase.outcome}
            </Term>
            <Term label={t.at}>{legalCase.outcome_at ? formatIsoDateBR(legalCase.outcome_at) : '—'}</Term>
            <Term label={t.amount}>{legalCase.outcome_amount ?? '—'}</Term>
        </dl>
    );
}

interface FieldsProps {
    data: OutcomeData;
    errors: Partial<Record<keyof OutcomeData, string>>;
    setField: (field: 'outcome' | 'outcome_at' | 'outcome_amount', value: string) => void;
}

function OutcomeFields({ data, errors, setField }: FieldsProps) {
    return (
        <>
            <FormField id="outcome" label={t.outcome} error={errors.outcome}>
                <Select
                    value={data.outcome}
                    onChange={(e) => setField('outcome', e.target.value)}
                    placeholder={t.noOutcome}
                    options={outcomeOptions}
                />
            </FormField>
            <FormField id="outcome_at" label={t.at} error={errors.outcome_at}>
                <Input type="date" value={data.outcome_at} onChange={(e) => setField('outcome_at', e.target.value)} />
            </FormField>
            <FormField id="outcome_amount" label={t.amount} hint={t.amountHint} error={errors.outcome_amount}>
                <Input
                    inputMode="decimal"
                    value={data.outcome_amount}
                    onChange={(e) => setField('outcome_amount', e.target.value)}
                />
            </FormField>
        </>
    );
}

function OutcomeForm({ caseId, legalCase }: { caseId: number; legalCase: CaseOutcomeView }) {
    const form = useForm<OutcomeData>({
        revision: legalCase.revision,
        outcome: legalCase.outcome ?? '',
        outcome_at: legalCase.outcome_at ?? '',
        outcome_amount: legalCase.outcome_amount ?? '',
    });
    const { data, setData, errors, processing } = form;

    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.put(`/erp/juridico/cases/${caseId}/desfecho`, { preserveScroll: true });
    };

    return (
        <form onSubmit={submit} noValidate className="grid gap-4 sm:grid-cols-3">
            <OutcomeFields data={data} errors={errors} setField={(field, value) => setData(field, value)} />
            {errors.revision && (
                <p role="alert" className="text-sm text-danger sm:col-span-3">
                    {errors.revision}
                </p>
            )}
            <div className="sm:col-span-3">
                <Button type="submit" disabled={processing}>
                    {processing ? t.saving : t.save}
                </Button>
                <p className="mt-2 text-xs text-foreground-muted">
                    {t.clearHint} {t.staleHint}
                </p>
            </div>
        </form>
    );
}

/**
 * Case outcome on the dossier (#71, #186). The form posts back the `revision` it was rendered with, so a stale tab is
 * refused by the server instead of overwriting a newer outcome.
 */
export default function CaseOutcomePanel({
    caseId,
    legalCase,
    canManage,
}: {
    caseId: number;
    legalCase: CaseOutcomeView;
    canManage: boolean;
}) {
    return (
        <Card as="section" aria-labelledby="case-outcome" className="p-6">
            <h2 id="case-outcome" className="mb-2 font-serif text-xl text-foreground">
                {t.title}
            </h2>
            <p className="mb-4 text-sm text-foreground-muted">{t.intro}</p>
            <OutcomeSummary legalCase={legalCase} />
            {canManage && <OutcomeForm caseId={caseId} legalCase={legalCase} />}
        </Card>
    );
}
