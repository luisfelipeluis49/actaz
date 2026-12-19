import { Link } from '@inertiajs/react';

import { assistenteText as text } from '../../i18n/assistente';
import { SectionLabel } from '../law/tools/Notice';
import { Badge, Card } from '../ui';
import { PlanReviewPanel } from './PlanReviewPanel';
import { ProposalList } from './ProposalList';
import type { AgentTypeOption, AttachmentItem, CitationItem, RunItem, SubtaskItem } from './session-types';

function RunAttachments({ attachments }: { attachments: AttachmentItem[] }) {
    return (
        <div>
            <SectionLabel className="mb-1">{text.attachedFilesTitle}</SectionLabel>
            <ul className="flex flex-wrap gap-2">
                {attachments.map((att) => (
                    <li
                        key={att.id}
                        className="rounded-control border border-border bg-surface-subtle px-2 py-1 text-xs text-foreground"
                    >
                        #{att.vault_document_id} · {att.mime_type} ({Math.max(1, Math.round(att.size_bytes / 1024))} KB)
                    </li>
                ))}
            </ul>
        </div>
    );
}

function RunSubtasks({ subtasks }: { subtasks: SubtaskItem[] }) {
    return (
        <div>
            <SectionLabel className="mb-2">{text.subtasksTitle}</SectionLabel>
            <ul className="grid gap-2 sm:grid-cols-2">
                {subtasks.map((st) => (
                    <li key={st.id} className="rounded-control border border-border bg-surface-subtle p-3 text-sm">
                        <div className="flex items-center justify-between gap-2">
                            <span className="font-semibold text-foreground">{st.agent_label}</span>
                            <span className="text-xs font-medium text-foreground">
                                {text.subtaskStatus[st.status] ?? st.status}
                            </span>
                        </div>
                        <p className="mt-1 text-xs text-foreground">{st.objective}</p>
                        {st.error_message && <p className="mt-1 text-xs text-danger">{st.error_message}</p>}
                    </li>
                ))}
            </ul>
        </div>
    );
}

function Citations({ citations }: { citations: CitationItem[] }) {
    return (
        <div className="pt-2">
            <h4 className="text-xs font-semibold text-foreground-muted uppercase">{text.citationsTitle}</h4>
            <ul className="mt-1 flex flex-wrap gap-2">
                {citations.map((citation) => (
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
        </div>
    );
}

function RunAnswer({ run }: { run: RunItem }) {
    return (
        <div className="space-y-2 border-t border-border pt-3">
            <h3 className="text-sm font-semibold text-foreground">{text.answerTitle}</h3>
            <div className="text-sm whitespace-pre-wrap text-foreground">{run.answer}</div>
            {run.has_uncited_claims && (
                <p role="note" className="rounded-control bg-warning-subtle px-3 py-2 text-xs text-warning-emphasis">
                    {text.uncitedNotice}
                </p>
            )}
            {run.fabricated_citations && run.fabricated_citations.length > 0 && (
                <p role="alert" className="rounded-control bg-danger-subtle px-3 py-2 text-xs text-danger-emphasis">
                    {text.fabricatedNotice} {run.fabricated_citations.join(', ')}
                </p>
            )}
            {run.citations.length > 0 && <Citations citations={run.citations} />}
        </div>
    );
}

export function RunCard({
    sessionId,
    run,
    agentTypes,
}: {
    sessionId: number;
    run: RunItem;
    agentTypes: AgentTypeOption[];
}) {
    return (
        <Card as="article" className="space-y-4 p-5">
            <div className="flex items-start justify-between gap-4">
                <p className="font-medium text-foreground">{run.prompt}</p>
                <Badge className="shrink-0">{text.runStatus[run.status] ?? run.status}</Badge>
            </div>
            {run.status === 'aguardando_aprovacao' && (
                <PlanReviewPanel sessionId={sessionId} run={run} agentTypes={agentTypes} />
            )}
            {run.status === 'cancelled' && (
                <p className="rounded-control bg-surface-subtle px-3 py-2 text-xs text-foreground">
                    {text.planReview.cancelledNotice}
                </p>
            )}
            {run.attachments && run.attachments.length > 0 && <RunAttachments attachments={run.attachments} />}
            {run.subtasks.length > 0 && <RunSubtasks subtasks={run.subtasks} />}
            {run.proposals.length > 0 && <ProposalList sessionId={sessionId} proposals={run.proposals} />}
            {run.answer && <RunAnswer run={run} />}
            {run.error_code && !run.answer && (
                <p role="alert" className="text-sm text-danger">
                    {text.runErrors[run.error_code] ?? text.runErrorFallback}
                </p>
            )}
        </Card>
    );
}
