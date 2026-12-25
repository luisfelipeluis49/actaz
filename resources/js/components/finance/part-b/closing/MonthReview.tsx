import { Link, useForm } from '@inertiajs/react';
import { useState } from 'react';

import { CLOSING_PAGE, closingText as text, monthName } from '../../../../i18n/month-closing';
import { Badge, Button, type Fact, Facts, FormField, Notice, Section, Textarea, useConfirm } from '../../../ui';
import { bind } from '../forms/bind';
import { FormDialog, WIDE } from '../forms/FormDialog';
import { money } from '../money';
import type { Review } from './types';

const linkClass = 'ax-focus-ring rounded-control underline';

function estimateFact(review: Review): Fact | null {
    if (!review.estimate) return null;
    const { calculated, net_due_cents } = review.estimate;
    return {
        label: text.estimate,
        value: (
            <>
                <span className="tabular-nums">{calculated ? money(net_due_cents) : text.notCalculated}</span>{' '}
                <Link className={linkClass} href={`/erp/adm/impostos?month=${review.month}`}>
                    {text.seeTaxes}
                </Link>
            </>
        ),
    };
}

/** What companies and people paid: the Carnê-Leão counts only what people paid. */
function payerFacts({ payer_split: rows }: Review) {
    const types = [...new Set(rows.map((row) => row.payer_type))].filter((type) => type in text.payers);
    return types.map((type) => {
        const cents = rows
            .filter((row) => row.payer_type === type)
            .reduce((sum, row) => sum + BigInt(row.total_cents), 0n);
        return { label: text.payers[type], cents: cents.toString() };
    });
}

function Figures({ review }: { review: Review }) {
    const { result } = review;
    const amount = (label: string, cents: string) => ({
        label,
        value: <span className="font-semibold tabular-nums">{money(cents)}</span>,
    });
    return (
        <>
            <p className="mb-3 text-sm text-foreground-muted">{text.result[result.recognition]}</p>
            <Facts
                columns={2}
                items={[
                    amount(text.income, result.income_cents),
                    ...payerFacts(review).map(({ label, cents }) => amount(label, cents)),
                    amount(text.expense, result.expense_cents),
                    amount(text.net, result.result_cents),
                    estimateFact(review),
                ]}
            />
            {review.estimate && <p className="mt-4 text-xs text-foreground-muted">{text.disclaimer}</p>}
        </>
    );
}

function Pending({ review }: { review: Review }) {
    const lines = [
        review.pending_lines > 0 && text.pendingLines(review.pending_lines),
        review.drafts > 0 && text.drafts(review.drafts),
        review.earlier_open.length > 0 && text.earlierOpen(review.earlier_open),
    ].filter((line): line is string => Boolean(line));
    if (lines.length === 0) return <p className="text-sm text-foreground">{text.allClear}</p>;
    return (
        <Notice tone="warning">
            <ul className="space-y-2">
                {lines.map((line) => (
                    <li key={line}>{line}</li>
                ))}
            </ul>
        </Notice>
    );
}

function CloseButton({ review }: { review: Review }) {
    const confirm = useConfirm();
    const form = useForm({ month: review.month, digest: review.digest });
    const close = async () => {
        const sure = await confirm({
            title: text.closeTitle(review.month),
            description: text.closeBody,
            confirmLabel: text.close,
        });
        if (sure) form.post(CLOSING_PAGE, { preserveScroll: true });
    };
    return (
        <Button onClick={() => void close()} loading={form.processing}>
            {text.close}
        </Button>
    );
}

function OpenMonth({ review, canClose }: { review: Review; canClose: boolean }) {
    return (
        <Section title={text.beforeTitle}>
            <div className="space-y-4">
                <Pending review={review} />
                <p className="text-sm text-foreground-muted">{canClose ? text.whatCloses : text.cannotClose}</p>
                {/* The figures it closes are part of the form, so new ones need a new form. */}
                {canClose && <CloseButton key={review.digest} review={review} />}
            </div>
        </Section>
    );
}

function ReopenDialog({ month, onClose }: { month: string; onClose: () => void }) {
    const form = useForm({ month, reason: '' });
    const submit = () => form.post(`${CLOSING_PAGE}/reaberturas`, { preserveScroll: true, onSuccess: onClose });
    return (
        <FormDialog
            title={text.reopenTitle(month)}
            form={form}
            onSubmit={submit}
            onClose={onClose}
            submitLabel={text.reopen}
            tone="danger"
        >
            <p className={`${WIDE} text-sm text-foreground-muted`}>{text.reopenBody}</p>
            <FormField label={text.reason} hint={text.reasonHint} error={form.errors.reason} className={WIDE}>
                <Textarea rows={3} maxLength={500} {...bind(form, 'reason')} required />
            </FormField>
        </FormDialog>
    );
}

function ClosedMonth({ review, canReopen }: { review: Review; canReopen: boolean }) {
    const [asking, setAsking] = useState(false);
    return (
        <Section title={text.isClosed(review.month)}>
            <div className="space-y-4">
                <p className="text-sm text-foreground">{text.lateCorrection}</p>
                {canReopen ? (
                    <Button variant="secondary" onClick={() => setAsking(true)}>
                        {text.reopen}
                    </Button>
                ) : (
                    <p className="text-sm text-foreground-muted">{text.onlyAdministrator}</p>
                )}
            </div>
            {asking && <ReopenDialog month={review.month} onClose={() => setAsking(false)} />}
        </Section>
    );
}

type MonthReviewProps = { review: Review; canClose: boolean; canReopen: boolean };

export function MonthReview({ review, canClose, canReopen }: MonthReviewProps) {
    const badge = <Badge tone={review.closed ? 'success' : 'neutral'}>{review.closed ? text.closed : text.open}</Badge>;
    return (
        <>
            <Section
                title={<span className="block first-letter:uppercase">{monthName(review.month)}</span>}
                actions={badge}
            >
                <Figures review={review} />
            </Section>
            {review.closed ? (
                <ClosedMonth review={review} canReopen={canReopen} />
            ) : (
                <OpenMonth review={review} canClose={canClose} />
            )}
        </>
    );
}
