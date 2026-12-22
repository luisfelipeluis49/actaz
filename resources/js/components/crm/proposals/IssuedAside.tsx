import { formatDateBR } from '../../../i18n/pt-BR';
import { issuedText as text, reviewText } from '../../../i18n/proposals';
import { cn, Section } from '../../ui';
import { CrmIcon, type CrmIconName } from '../icons';
import { Amounts } from './FeeResult';
import { Warnings } from './Findings';
import { warningsOf } from './review';
import type { Assessment, Version } from './types';

export type Audit = { review: { assessment: Assessment }; confirmation: { codes: string[] } };
export type IssuedStatus = Exclude<Version['status'], 'draft'>;

const MARKS: Record<IssuedStatus, [icon: CrmIconName, look: string]> = {
    sent: ['clock', 'bg-info-subtle text-info-emphasis'],
    accepted: ['check', 'bg-success-subtle text-success-emphasis'],
    rejected: ['stop', 'bg-danger-subtle text-danger-emphasis'],
    expired: ['clock', 'bg-warning-subtle text-warning-emphasis'],
};

type StepProps = { mark: [CrmIconName, string]; title: string; note: string | null };

function Step({ mark: [icon, look], title, note }: StepProps) {
    return (
        <li className="relative flex gap-3 pb-5 last:pb-0 [&:not(:last-child)]:before:absolute [&:not(:last-child)]:before:top-8 [&:not(:last-child)]:before:bottom-0 [&:not(:last-child)]:before:left-4 [&:not(:last-child)]:before:w-px [&:not(:last-child)]:before:bg-border-strong">
            <span className={cn('grid size-8 shrink-0 place-items-center rounded-full', look)}>
                <CrmIcon name={icon} />
            </span>
            <div className="min-w-0 pt-1">
                <p className="text-sm font-medium">{title}</p>
                {note && <p className="mt-0.5 text-xs text-foreground-muted">{note}</p>}
            </div>
        </li>
    );
}

function Progress({ proposal }: { proposal: Version }) {
    const status = proposal.status as IssuedStatus;
    const on = (date: string | null) => date && formatDateBR(date);
    const valid = on(proposal.valid_until);
    const last = status === 'sent' || status === 'expired' ? valid && text.until(valid) : on(proposal.resolved_on);
    return (
        <ol>
            <Step mark={['send', MARKS.sent[1]]} title={text.steps.issued} note={on(proposal.sent_on)} />
            <Step mark={MARKS[status]} title={text.steps[status]} note={last} />
        </ol>
    );
}

/** What was known and confirmed when it was issued. Only for whoever manages proposals. */
function Analysis({ audit }: { audit: Audit }) {
    const { assessment } = audit.review;
    const warnings = warningsOf(assessment);
    return (
        <Section title={text.analysis} description={text.analysisHint}>
            <div className="space-y-5">
                <Amounts assessment={assessment} />
                <Warnings
                    title={reviewText.warnings(warnings.length)}
                    findings={warnings}
                    answer={({ code }) =>
                        audit.confirmation.codes.includes(code) && (
                            <p className="flex items-center gap-1.5 text-xs font-medium text-success-emphasis">
                                <CrmIcon name="check" className="size-3.5" />
                                {reviewText.confirmed}
                            </p>
                        )
                    }
                />
            </div>
        </Section>
    );
}

export function IssuedAside({ proposal, audit }: { proposal: Version; audit: Audit | null }) {
    return (
        <div className="min-w-0 space-y-4">
            <Section title={text.progress}>
                <Progress proposal={proposal} />
            </Section>
            {audit && <Analysis audit={audit} />}
        </div>
    );
}
