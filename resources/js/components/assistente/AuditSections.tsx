import { Link } from '@inertiajs/react';
import type { ReactNode } from 'react';

import { assistenteText as text } from '../../i18n/assistente';
import { Badge } from '../ui';
import type { RunAuditView, ToolCallAudit } from './audit-types';

const itemClass = 'rounded-control border border-border bg-surface-subtle px-3 py-1.5 text-xs text-foreground';

export function AuditSection(props: {
    id: string;
    title: string;
    empty: string;
    isEmpty: boolean;
    children: ReactNode;
}) {
    return (
        <section aria-labelledby={props.id} className="space-y-2">
            <h3 id={props.id} className="text-xs font-semibold tracking-wide text-foreground-muted uppercase">
                {props.title}
            </h3>
            {props.isEmpty ? <p className="text-xs text-foreground-muted">{props.empty}</p> : props.children}
        </section>
    );
}

export function PlanSteps({ run }: { run: RunAuditView }) {
    return (
        <ol className="space-y-1.5">
            {run.plan.map((step, idx) => (
                <li key={`${step.agent_type}-${idx}`} className={`${itemClass} py-2`}>
                    <span className="font-semibold">{step.agent_label}</span>
                    {step.objective ? `: ${step.objective}` : ''}
                </li>
            ))}
        </ol>
    );
}

export function PlanRevisions({ run }: { run: RunAuditView }) {
    return (
        <ul className="space-y-1">
            {run.plan_revisions.map((rev) => (
                <li key={rev.id} className={itemClass}>
                    <span className="font-semibold">
                        v{rev.revision} — {text.planRevisionActionLabels[rev.action] ?? rev.action}
                    </span>{' '}
                    · {text.userLabel}
                    {rev.user_id} · {rev.created_at}
                </li>
            ))}
        </ul>
    );
}

export function ProposalAuditList({ run }: { run: RunAuditView }) {
    return (
        <ul className="space-y-1">
            {run.proposals.map((prop) => (
                <li key={prop.id} className={itemClass}>
                    <span className="font-semibold">
                        #{prop.id} · {text.proposalKindLabels[prop.kind] ?? prop.kind}
                    </span>{' '}
                    — {text.proposalStatusLabels[prop.status] ?? prop.status}
                    {prop.decided_by_id !== null && ` · ${text.userLabel}${prop.decided_by_id}`}
                    {prop.executed_record_type &&
                        prop.executed_record_id !== null &&
                        ` · ${prop.executed_record_type}:${prop.executed_record_id}`}
                </li>
            ))}
        </ul>
    );
}

function ToolCallCard({ tc }: { tc: ToolCallAudit }) {
    return (
        <li className="rounded-control border border-border bg-surface-subtle p-3 text-xs text-foreground">
            <div className="flex flex-wrap items-center justify-between gap-2">
                <span className="font-mono font-semibold text-foreground">{tc.tool_name}</span>
                <Badge>{text.outcomeLabels[tc.outcome] ?? tc.outcome}</Badge>
            </div>
            <p className="mt-1">
                {text.toolArgsLabel}: <code>{JSON.stringify(tc.argument_ids)}</code>
            </p>
            {tc.cited_refs.length > 0 && (
                <p className="mt-1">
                    {text.toolRefsLabel}: <code>{tc.cited_refs.join(', ')}</code>
                </p>
            )}
            {tc.touched_case_ids.length > 0 && (
                <p className="mt-1">
                    {text.toolCasesLabel}: {tc.touched_case_ids.join(', ')}
                </p>
            )}
        </li>
    );
}

export function ToolCallList({ run }: { run: RunAuditView }) {
    return (
        <ul className="space-y-2">
            {run.tool_calls.map((tc) => (
                <ToolCallCard key={tc.id} tc={tc} />
            ))}
        </ul>
    );
}

function AnswerNotices({ run }: { run: RunAuditView }) {
    return (
        <>
            {run.citation_verification_unavailable && (
                <p role="note" className="rounded-control bg-surface-subtle px-3 py-2 text-xs text-foreground">
                    {text.citationVerificationUnavailable}
                </p>
            )}
            {run.has_uncited_claims && (
                <p
                    role="note"
                    className="rounded-control bg-warning-subtle px-3 py-2 text-xs font-medium text-warning-emphasis"
                >
                    {text.uncitedHighlight}
                </p>
            )}
            {run.fabricated_citations.length > 0 && (
                <p
                    role="alert"
                    className="rounded-control bg-danger-subtle px-3 py-2 text-xs font-medium text-danger-emphasis"
                >
                    {text.fabricatedNotice} {run.fabricated_citations.join(', ')}
                </p>
            )}
        </>
    );
}

export function AuditAnswer({ run }: { run: RunAuditView }) {
    const tone = run.has_uncited_claims ? 'border border-warning/40 bg-warning-subtle' : 'bg-surface-subtle';
    return (
        <section aria-labelledby={`answer-${run.id}`} className="space-y-2 border-t border-border pt-4">
            <h3 id={`answer-${run.id}`} className="text-sm font-semibold text-foreground">
                {text.answerTitle}
            </h3>
            <div className={`rounded-control p-3 text-sm whitespace-pre-wrap text-foreground ${tone}`}>
                {run.answer}
            </div>
            <AnswerNotices run={run} />
            {run.citations.length > 0 && (
                <ul className="flex flex-wrap gap-2 pt-1">
                    {run.citations.map((citation) => (
                        <li key={citation.ref_key}>
                            <Link
                                href={citation.href}
                                className="ax-focus-ring inline-block rounded-control border border-info/40 bg-info-subtle px-2.5 py-1 text-xs font-medium text-info-emphasis hover:underline"
                            >
                                {citation.label}
                            </Link>
                        </li>
                    ))}
                </ul>
            )}
        </section>
    );
}
