import { useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { clientFundsText as text } from '../../../../i18n/client-funds';
import type { FeeSource } from '../../../law/cases/fees/billing-plan';
import { EventTargetField } from '../../../law/cases/fees/EventTarget';
import { Button, Card, Notice } from '../../../ui';
import { SectionTitle } from '../shared';
import { path } from './funds-types';

/** The open months and instalments of one case that this person may see. */
export type FeeChoice = { case_id: number; contact_ids: number[]; reference: string; sources: FeeSource[] };

/** What the server asks about a fee kept without a title. `said` is `null` when nobody answered. */
export type FeeQuestion = { said: string | null; choices: FeeChoice[] };

/** Months repeat between cases, so an answer carries its case: `12|mes:2027-03`. */
const separator = '|';

export function targetsOf(choices: FeeChoice[]): FeeSource[] {
    const several = choices.length > 1;
    return choices.flatMap(({ case_id: caseId, reference, sources }) =>
        sources.map((source) => ({
            ...source,
            target: `${caseId}${separator}${source.target}`,
            description: several ? `${source.description} · ${reference}` : source.description,
        })),
    );
}

/** The answer as the server reads it. */
export function answerOf(value: string) {
    const [caseId, target] = value.split(separator);
    return target ? { fee_case_id: Number(caseId), fee_target: target } : { fee_case_id: null, fee_target: value };
}

type FormProps = { statementId: number; question: FeeQuestion };

function AnswerForm({ statementId, question }: FormProps) {
    const form = useForm({ answer: '' });
    const errors: Record<string, string | undefined> = form.errors;
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.transform(({ answer }) => answerOf(answer));
        form.put(`${path}/prestacoes/${statementId}/honorario`, {
            preserveScroll: true,
            onSuccess: () => form.reset(),
        });
    };
    return (
        <form onSubmit={submit} className="grid gap-3">
            <EventTargetField
                sources={targetsOf(question.choices)}
                value={form.data.answer}
                onChange={(answer) => form.setData('answer', answer)}
                error={errors.fee_target ?? errors.fee_case_id}
            />
            <Button type="submit" className="justify-self-start" disabled={form.processing}>
                {question.said ? text.changeFeeAnswer : text.saveFeeAnswer}
            </Button>
        </form>
    );
}

/** What the fee kept in this statement pays for, and the way to say it for an old one. */
export function StatementFeeSection({ canManage, ...props }: FormProps & { canManage: boolean }) {
    const { said, choices } = props.question;
    return (
        <Card as="section" aria-labelledby="statement-fee-heading" className="space-y-3 p-5">
            <SectionTitle id="statement-fee-heading" size="lg">
                {text.feeAnswerTitle}
            </SectionTitle>
            {said ? (
                <p className="text-sm">{text.feeAnswer(said)}</p>
            ) : (
                <Notice tone="warning">{text.feeUnanswered}</Notice>
            )}
            {canManage && choices.length > 0 && <AnswerForm {...props} />}
        </Card>
    );
}
