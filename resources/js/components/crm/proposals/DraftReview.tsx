import { router } from '@inertiajs/react';
import { useId, useState } from 'react';

import { draftText as text, proposalText, reviewText } from '../../../i18n/proposals';
import { Swap } from '../../motion';
import { Button, Facts, Notice } from '../../ui';
import { CheckRow } from '../CheckRow';
import { Amounts } from './FeeResult';
import { Blocks, Warnings } from './Findings';
import { blocksOf, reviewOnScreen, warningsOf } from './review';
import type { Assessment, Parties, Terms } from './types';
import { feeRequest, useAssessment } from './useAssessment';

export type Review = { parties: Parties; assessment: Assessment };

/** Confirmations belong to the review they were given for: another one starts without any. */
function useIssue(href: string, digest: string) {
    const [answers, setAnswers] = useState({ digest, codes: [] as string[] });
    const [errors, setErrors] = useState<Record<string, string>>({});
    const [sending, setSending] = useState(false);
    const codes = answers.digest === digest ? answers.codes : [];
    const others = (code: string) => codes.filter((known) => known !== code);
    const confirm = (code: string, on: boolean) =>
        setAnswers({ digest, codes: on ? [...others(code), code] : others(code) });
    const send = () =>
        router.post(
            `${href}/enviar`,
            { digest, confirmations: codes },
            {
                preserveScroll: 'errors',
                onStart: () => setSending(true),
                onError: setErrors,
                onFinish: () => setSending(false),
            },
        );
    return { codes, confirm, send, sending, problems: Object.values(errors) };
}

function PartyFacts({ parties }: { parties: Parties }) {
    const lawyer = [parties.lawyer, parties.oab ?? text.missingOab].filter(Boolean).join(', ');
    return (
        <Facts
            columns={1}
            items={[
                { label: proposalText.client, value: parties.client },
                { label: proposalText.firm, value: parties.firm },
                { label: proposalText.lawyer, value: lawyer },
            ]}
        />
    );
}

type ReviewProps = {
    opportunityId: number;
    /** Address of this version. */
    href: string;
    digest: string;
    review: Review;
    /** The terms the review is about, and the ones on the screen when they are not the same. */
    terms: Terms;
    unsaved: Terms | null;
    saving: boolean;
};

type Issue = ReturnType<typeof useIssue>;

/** What the rules say of the draft as it is on the screen. The server is asked only about other fees. */
function useReview({ opportunityId, review, terms, unsaved }: ReviewProps) {
    const saved = review.assessment;
    const request = unsaved && feeRequest(unsaved.fee, unsaved);
    const isKnown = request === feeRequest(terms.fee, terms);
    const { assessment: fees, ...state } = useAssessment(opportunityId, isKnown ? null : request);
    return { assessment: unsaved ? reviewOnScreen(saved, fees ?? saved, unsaved) : saved, ...state };
}

/** Amounts, what stops the proposal and the warnings, which only a saved draft can have confirmed. */
function Judgement({ issue, ...props }: ReviewProps & { issue: Issue }) {
    const { assessment, busy, failed } = useReview(props);
    const warnings = warningsOf(assessment);
    const isSaved = props.unsaved === null;
    return (
        <div
            aria-live="polite"
            aria-busy={busy || undefined}
            className="space-y-5 transition-opacity aria-busy:opacity-60"
        >
            {failed && (
                <Notice tone="danger" role="alert">
                    {reviewText.failed}
                </Notice>
            )}
            <Amounts assessment={assessment} />
            <Blocks findings={blocksOf(assessment)} />
            <Warnings
                title={reviewText.toConfirm(warnings.length)}
                findings={warnings}
                answer={({ code }) => (
                    <CheckRow
                        checked={isSaved && issue.codes.includes(code)}
                        disabled={!isSaved}
                        onChange={(on) => issue.confirm(code, on)}
                    >
                        {reviewText.confirm}
                    </CheckRow>
                )}
            />
        </div>
    );
}

/** What is still missing before it can be issued. */
function reasonToWait({ unsaved, review }: ReviewProps, confirmed: number): string | null {
    if (unsaved) return text.unsavedFirst;
    if (blocksOf(review.assessment).length > 0) return text.blocked;
    return warningsOf(review.assessment).length > confirmed ? text.unconfirmed : null;
}

function SendFooter({ issue, reason, saving }: { issue: Issue; reason: string | null; saving: boolean }) {
    return (
        <footer className="space-y-3 border-t border-border px-5 py-4">
            {issue.problems.length > 0 && (
                <Notice tone="danger" role="alert">
                    {issue.problems.join(' ')}
                </Notice>
            )}
            <p role="status" className="text-sm font-medium">
                <Swap value={reason}>{reason ?? text.ready}</Swap>
            </p>
            <Button
                className="w-full"
                disabled={reason !== null || saving}
                loading={issue.sending}
                onClick={issue.send}
            >
                {text.send}
            </Button>
            <p className="text-xs leading-relaxed text-foreground-muted">{text.sendingNote}</p>
        </footer>
    );
}

/** Beside the draft all the way down: what the rules say of it, who signs it, and the button that issues it. */
export function DraftReview(props: ReviewProps) {
    const id = useId();
    const issue = useIssue(props.href, props.digest);
    return (
        <section
            aria-labelledby={id}
            data-surface="solid"
            className="flex min-h-0 flex-col rounded-card border border-border bg-surface text-foreground shadow-elev-1 xl:sticky xl:top-20 xl:max-h-[calc(100dvh-13rem)]"
        >
            <div className="min-h-0 space-y-5 overflow-y-auto p-5">
                <h2 id={id} className="text-[1.0625rem] leading-snug font-semibold">
                    {text.review}
                </h2>
                <Judgement {...props} issue={issue} />
                <PartyFacts parties={props.review.parties} />
            </div>
            <SendFooter issue={issue} reason={reasonToWait(props, issue.codes.length)} saving={props.saving} />
        </section>
    );
}
