import { assistenteText as text } from '../../i18n/assistente';
import { unreadableText } from '../../i18n/unreadable';
import { Badge, buttonClasses, Card } from '../ui';
import type { RunAuditView } from './audit-types';
import { AuditLlmCalls } from './AuditLlmCalls';
import { AuditAnswer, AuditSection, PlanRevisions, PlanSteps, ProposalAuditList, ToolCallList } from './AuditSections';

function AuditRunHeader({ sessionId, run }: { sessionId: number; run: RunAuditView }) {
    const exportBase = `/erp/juridico/agentes/${sessionId}/runs/${run.id}/auditoria`;
    return (
        <div className="flex flex-wrap items-start justify-between gap-4 border-b border-border pb-4">
            <div className="space-y-1">
                <div className="flex items-center gap-2">
                    <h2 className="text-base font-semibold text-foreground">
                        {text.runLabel}
                        {run.id}
                    </h2>
                    <Badge>{text.runStatus[run.status as keyof typeof text.runStatus] ?? run.status}</Badge>
                    {run.plan_auto_approved && <Badge tone="info">{text.planAutoApprovedBadge}</Badge>}
                </div>
                {run.prompt && <p className="text-sm text-foreground">{run.prompt}</p>}
                <p className="text-xs text-foreground-muted tabular-nums">
                    {text.llmTokensLabel}: {run.tokens_used} / {run.token_budget}
                </p>
            </div>
            <div className="flex items-center gap-2">
                <a href={`${exportBase}.json`} className={buttonClasses('secondary', 'sm')}>
                    {text.exportJson}
                </a>
                <a href={`${exportBase}.csv`} className={buttonClasses('secondary', 'sm')}>
                    {text.exportCsv}
                </a>
            </div>
        </div>
    );
}

function auditSections(run: RunAuditView) {
    return [
        {
            key: 'plan',
            title: text.planTitle,
            empty: run.plan_unreadable ? unreadableText.planLost : text.planEmpty,
            isEmpty: run.plan.length === 0,
            body: <PlanSteps run={run} />,
        },
        {
            key: 'plan-revisions',
            title: text.planRevisionsTitle,
            empty: text.planRevisionsEmpty,
            isEmpty: run.plan_revisions.length === 0,
            body: <PlanRevisions run={run} />,
        },
        {
            key: 'proposals',
            title: text.proposalsAuditTitle,
            empty: text.proposalsAuditEmpty,
            isEmpty: run.proposals.length === 0,
            body: <ProposalAuditList run={run} />,
        },
        {
            key: 'llm',
            title: text.llmCallsTitle,
            empty: text.llmCallsEmpty,
            isEmpty: run.llm_calls.length === 0,
            body: <AuditLlmCalls calls={run.llm_calls} />,
        },
        {
            key: 'tools',
            title: text.toolCallsTitle,
            empty: text.toolCallsEmpty,
            isEmpty: run.tool_calls.length === 0,
            body: <ToolCallList run={run} />,
        },
    ];
}

export function AuditRunCard({ sessionId, run }: { sessionId: number; run: RunAuditView }) {
    return (
        <Card as="article" className="space-y-5 p-5">
            <AuditRunHeader sessionId={sessionId} run={run} />
            {auditSections(run).map((section) => (
                <AuditSection
                    key={section.key}
                    id={`${section.key}-${run.id}`}
                    title={section.title}
                    empty={section.empty}
                    isEmpty={section.isEmpty}
                >
                    {section.body}
                </AuditSection>
            ))}
            {run.answer && <AuditAnswer run={run} />}
        </Card>
    );
}
