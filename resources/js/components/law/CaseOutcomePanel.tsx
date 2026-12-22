import { useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { Button, Facts, FormField, Input, Notice, Select } from '@/components/ui';

import { formatIsoDateBR } from '../../i18n/cases';
import { outcomeLabels, outcomeOptions, outcomeText as t } from '../../i18n/jurimetria';
import FormFromButton, { FormEnd } from './cases/FormFromButton';

export interface CaseOutcomeView {
    outcome: string | null;
    outcome_at: string | null;
    outcome_amount: string | null;
    revision: number;
}

type OutcomeData = { revision: number; outcome: string; outcome_at: string; outcome_amount: string };

function OutcomeSummary({ legalCase: { outcome, outcome_at, outcome_amount } }: { legalCase: CaseOutcomeView }) {
    if (!outcome) {
        return (
            <p>
                {t.none} {t.intro}
            </p>
        );
    }
    return (
        <Facts
            columns={3}
            items={[
                { label: t.outcome, value: <strong>{outcomeLabels[outcome] ?? outcome}</strong> },
                { label: t.at, value: outcome_at && formatIsoDateBR(outcome_at) },
                { label: t.amount, value: outcome_amount },
            ]}
        />
    );
}

interface FieldsProps {
    data: OutcomeData;
    errors: Partial<Record<keyof OutcomeData, string>>;
    setField: (field: 'outcome' | 'outcome_at' | 'outcome_amount', value: string) => void;
}

function OutcomeFields({ data, errors, setField }: FieldsProps) {
    return (
        <div className="grid items-start gap-4 sm:grid-cols-3">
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
        </div>
    );
}

interface FormProps {
    caseId: number;
    legalCase: CaseOutcomeView;
    onDone: () => void;
}

function OutcomeForm({ caseId, legalCase, onDone }: FormProps) {
    const form = useForm<OutcomeData>({
        revision: legalCase.revision,
        outcome: legalCase.outcome ?? '',
        outcome_at: legalCase.outcome_at ?? '',
        outcome_amount: legalCase.outcome_amount ?? '',
    });
    const { data, setData, errors, processing } = form;

    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.put(`/erp/juridico/cases/${caseId}/desfecho`, { preserveScroll: true, onSuccess: onDone });
    };

    return (
        <form onSubmit={submit} noValidate className="space-y-4">
            <OutcomeFields data={data} errors={errors} setField={(field, value) => setData(field, value)} />
            {errors.revision && (
                <Notice tone="danger" role="alert">
                    {errors.revision}
                </Notice>
            )}
            <FormEnd onCancel={onDone}>
                <Button type="submit" size="sm" loading={processing} loadingLabel={t.saving}>
                    {t.save}
                </Button>
            </FormEnd>
        </form>
    );
}

/**
 * Case outcome on the dossier (#71, #186), a block of the case's facts. The form posts back the `revision` it was
 * opened with, so a stale tab is refused by the server instead of overwriting a newer outcome.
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
    const { outcome } = legalCase;
    const summary = <OutcomeSummary legalCase={legalCase} />;
    return (
        <section aria-labelledby="case-outcome">
            <h3 id="case-outcome" className="mb-1.5 text-[0.8125rem] font-semibold text-foreground">
                {t.title}
            </h3>
            {canManage ? (
                <FormFromButton
                    button={outcome ? 'Alterar desfecho' : 'Registrar desfecho'}
                    label={t.title}
                    form={(close) => <OutcomeForm caseId={caseId} legalCase={legalCase} onDone={close} />}
                >
                    {summary}
                </FormFromButton>
            ) : (
                <div className="text-sm text-foreground-muted">{summary}</div>
            )}
        </section>
    );
}
