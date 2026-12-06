import { Head, Link } from '@inertiajs/react';
import { assistenteText as text } from '../../../i18n/assistente';
import ErpLayout from '../../../layouts/ErpLayout';

interface CitationItem {
    ref_key: string;
    kind: string;
    id: number;
    label: string;
    href: string;
}

interface PlanStepAudit {
    agent_type: string;
    agent_label: string;
    objective: string | null;
}

interface PlanRevisionAudit {
    id: number;
    revision: number;
    action: string;
    user_id: number;
    created_at: string;
}

interface ProposalAudit {
    id: number;
    subtask_id: number;
    agent_type: string;
    kind: string;
    status: string;
    legal_case_id: number | null;
    decided_by_id: number | null;
    decided_at: string | null;
    executed_record_type: string | null;
    executed_record_id: number | null;
    created_at: string;
}

interface LlmCallAudit {
    id: number;
    role: string;
    subtask_id: number | null;
    tier: string | null;
    requested_tier: string | null;
    routing_purpose: string | null;
    routing_reason_code: string | null;
    routing_capped: boolean;
    routing_degraded: boolean;
    routing_escalated: boolean;
    fallback_used: boolean;
    provider: string | null;
    model: string | null;
    finish_reason: string | null;
    input_tokens: number | null;
    output_tokens: number | null;
    thought_tokens: number | null;
    total_tokens: number | null;
    latency_ms: number | null;
    request_id: string | null;
    created_at: string;
}

interface ToolCallAudit {
    id: number;
    subtask_id: number;
    tool_name: string;
    argument_ids: Record<string, unknown>;
    cited_refs: string[];
    touched_case_ids: number[];
    outcome: string;
    created_at: string;
}

interface RunAuditView {
    id: number;
    status: string;
    legal_case_id: number | null;
    prompt: string | null;
    plan: PlanStepAudit[];
    plan_auto_approved: boolean;
    plan_revisions: PlanRevisionAudit[];
    proposals: ProposalAudit[];
    llm_calls: LlmCallAudit[];
    tool_calls: ToolCallAudit[];
    answer: string | null;
    citations: CitationItem[];
    has_uncited_claims: boolean;
    fabricated_citations: string[];
    citation_verification_unavailable: boolean;
    error_code: string | null;
    token_budget: number;
    tokens_used: number;
    started_at: string | null;
    finished_at: string | null;
    created_at: string;
}

interface Props {
    firm_name: string;
    is_owner: boolean;
    session: {
        id: number;
        title: string | null;
        legal_case_id: number | null;
        user_id: number;
        created_at: string;
    };
    runs: RunAuditView[];
}

export default function AssistenteAudit({ firm_name, is_owner, session, runs }: Props) {
    const pageTitle = session.title
        ? `${text.auditPageTitle} — ${session.title}`
        : `${text.auditPageTitle} #${session.id}`;

    return (
        <ErpLayout firmName={firm_name} title={pageTitle}>
            <Head title={pageTitle} />
            <div className="max-w-5xl space-y-6">
                <div className="flex flex-wrap items-center justify-between gap-2">
                    <div className="flex items-center gap-4">
                        <Link
                            href={is_owner ? `/erp/juridico/agentes/${session.id}` : '/erp/juridico/agentes'}
                            className="text-sm font-medium text-indigo-800 hover:underline"
                        >
                            ← {is_owner ? text.backToSession : text.backToList}
                        </Link>
                    </div>
                    {session.legal_case_id !== null && (
                        <Link
                            href={`/erp/juridico/cases/${session.legal_case_id}`}
                            className="text-sm font-medium text-slate-700 underline"
                        >
                            {text.linkedCase}
                            {session.legal_case_id}
                        </Link>
                    )}
                </div>

                {!is_owner && (
                    <p
                        role="note"
                        className="rounded-md border border-indigo-200 bg-indigo-50 px-4 py-2.5 text-sm text-indigo-950"
                    >
                        {text.auditAccessNotice}
                    </p>
                )}

                <div className="space-y-6">
                    {runs.map((run) => (
                        <article key={run.id} className="space-y-5 rounded-lg border border-slate-200 bg-white p-5">
                            <div className="flex flex-wrap items-start justify-between gap-4 border-b border-slate-200 pb-4">
                                <div className="space-y-1">
                                    <div className="flex items-center gap-2">
                                        <h2 className="text-base font-semibold text-slate-900">
                                            {text.runLabel}
                                            {run.id}
                                        </h2>
                                        <span className="rounded-full bg-slate-100 px-2.5 py-0.5 text-xs font-semibold text-slate-800">
                                            {text.runStatus[run.status as keyof typeof text.runStatus] ?? run.status}
                                        </span>
                                        {run.plan_auto_approved && (
                                            <span className="rounded-full bg-indigo-50 px-2.5 py-0.5 text-xs font-semibold text-indigo-800">
                                                {text.planAutoApprovedBadge}
                                            </span>
                                        )}
                                    </div>
                                    {run.prompt && <p className="text-sm text-slate-700">{run.prompt}</p>}
                                    <p className="text-xs text-slate-600">
                                        {text.llmTokensLabel}: {run.tokens_used} / {run.token_budget}
                                    </p>
                                </div>
                                <div className="flex items-center gap-2">
                                    <a
                                        href={`/erp/juridico/agentes/${session.id}/runs/${run.id}/auditoria.json`}
                                        className="rounded-md border border-slate-300 bg-white px-3 py-1.5 text-xs font-semibold text-slate-800 hover:bg-slate-50"
                                    >
                                        {text.exportJson}
                                    </a>
                                    <a
                                        href={`/erp/juridico/agentes/${session.id}/runs/${run.id}/auditoria.csv`}
                                        className="rounded-md border border-slate-300 bg-white px-3 py-1.5 text-xs font-semibold text-slate-800 hover:bg-slate-50"
                                    >
                                        {text.exportCsv}
                                    </a>
                                </div>
                            </div>

                            <section aria-labelledby={`plan-${run.id}`} className="space-y-2">
                                <h3
                                    id={`plan-${run.id}`}
                                    className="text-xs font-semibold tracking-wide text-slate-600 uppercase"
                                >
                                    {text.planTitle}
                                </h3>
                                {run.plan.length === 0 ? (
                                    <p className="text-xs text-slate-600">{text.planEmpty}</p>
                                ) : (
                                    <ol className="space-y-1.5">
                                        {run.plan.map((step, idx) => (
                                            <li
                                                key={`${step.agent_type}-${idx}`}
                                                className="rounded border border-slate-200 bg-slate-50 px-3 py-2 text-xs text-slate-800"
                                            >
                                                <span className="font-semibold">{step.agent_label}</span>
                                                {step.objective ? `: ${step.objective}` : ''}
                                            </li>
                                        ))}
                                    </ol>
                                )}
                            </section>

                            <section aria-labelledby={`plan-revisions-${run.id}`} className="space-y-2">
                                <h3
                                    id={`plan-revisions-${run.id}`}
                                    className="text-xs font-semibold tracking-wide text-slate-600 uppercase"
                                >
                                    {text.planRevisionsTitle}
                                </h3>
                                {run.plan_revisions.length === 0 ? (
                                    <p className="text-xs text-slate-600">{text.planRevisionsEmpty}</p>
                                ) : (
                                    <ul className="space-y-1">
                                        {run.plan_revisions.map((rev) => (
                                            <li
                                                key={rev.id}
                                                className="rounded border border-slate-200 bg-slate-50 px-3 py-1.5 text-xs text-slate-800"
                                            >
                                                <span className="font-semibold">
                                                    v{rev.revision} —{' '}
                                                    {text.planRevisionActionLabels[rev.action] ?? rev.action}
                                                </span>{' '}
                                                · {text.userLabel}
                                                {rev.user_id} · {rev.created_at}
                                            </li>
                                        ))}
                                    </ul>
                                )}
                            </section>

                            <section aria-labelledby={`proposals-${run.id}`} className="space-y-2">
                                <h3
                                    id={`proposals-${run.id}`}
                                    className="text-xs font-semibold tracking-wide text-slate-600 uppercase"
                                >
                                    {text.proposalsAuditTitle}
                                </h3>
                                {run.proposals.length === 0 ? (
                                    <p className="text-xs text-slate-600">{text.proposalsAuditEmpty}</p>
                                ) : (
                                    <ul className="space-y-1">
                                        {run.proposals.map((prop) => (
                                            <li
                                                key={prop.id}
                                                className="rounded border border-slate-200 bg-slate-50 px-3 py-1.5 text-xs text-slate-800"
                                            >
                                                <span className="font-semibold">
                                                    #{prop.id} · {text.proposalKindLabels[prop.kind] ?? prop.kind}
                                                </span>{' '}
                                                — {text.proposalStatusLabels[prop.status] ?? prop.status}
                                                {prop.decided_by_id !== null &&
                                                    ` · ${text.userLabel}${prop.decided_by_id}`}
                                                {prop.executed_record_type &&
                                                    prop.executed_record_id !== null &&
                                                    ` · ${prop.executed_record_type}:${prop.executed_record_id}`}
                                            </li>
                                        ))}
                                    </ul>
                                )}
                            </section>

                            <section aria-labelledby={`llm-${run.id}`} className="space-y-2">
                                <h3
                                    id={`llm-${run.id}`}
                                    className="text-xs font-semibold tracking-wide text-slate-600 uppercase"
                                >
                                    {text.llmCallsTitle}
                                </h3>
                                {run.llm_calls.length === 0 ? (
                                    <p className="text-xs text-slate-600">{text.llmCallsEmpty}</p>
                                ) : (
                                    <div className="overflow-x-auto">
                                        <table className="w-full border-collapse text-left text-xs">
                                            <thead>
                                                <tr className="border-b border-slate-200 text-slate-600">
                                                    <th className="py-1.5 pr-3 font-semibold">#</th>
                                                    <th className="py-1.5 pr-3 font-semibold">{text.llmTierLabel}</th>
                                                    <th className="py-1.5 pr-3 font-semibold">
                                                        {text.llmRequestedTierLabel}
                                                    </th>
                                                    <th className="py-1.5 pr-3 font-semibold">{text.llmReasonLabel}</th>
                                                    <th className="py-1.5 pr-3 font-semibold">{text.llmFlagsLabel}</th>
                                                    <th className="py-1.5 pr-3 font-semibold">
                                                        {text.llmProviderLabel}
                                                    </th>
                                                    <th className="py-1.5 pr-3 font-semibold">{text.llmModelLabel}</th>
                                                    <th className="py-1.5 pr-3 font-semibold">{text.llmFinishLabel}</th>
                                                    <th className="py-1.5 pr-3 font-semibold">{text.llmTokensLabel}</th>
                                                    <th className="py-1.5 pr-3 font-semibold">
                                                        {text.llmLatencyLabel}
                                                    </th>
                                                    <th className="py-1.5 font-semibold">{text.llmRequestIdLabel}</th>
                                                </tr>
                                            </thead>
                                            <tbody className="divide-y divide-slate-100">
                                                {run.llm_calls.map((call) => (
                                                    <tr key={call.id}>
                                                        <td className="py-1.5 pr-3 font-medium text-slate-900">
                                                            {text.roleLabels[call.role] ?? call.role}
                                                        </td>
                                                        <td className="py-1.5 pr-3 text-slate-700">
                                                            {call.tier
                                                                ? (text.tierLabels[call.tier] ?? call.tier)
                                                                : '—'}
                                                        </td>
                                                        <td className="py-1.5 pr-3 text-slate-700">
                                                            {call.requested_tier
                                                                ? (text.tierLabels[call.requested_tier] ??
                                                                  call.requested_tier)
                                                                : '—'}
                                                        </td>
                                                        <td className="py-1.5 pr-3 text-slate-700">
                                                            {call.routing_reason_code
                                                                ? (text.routingReasons[call.routing_reason_code] ??
                                                                  call.routing_reason_code)
                                                                : '—'}
                                                        </td>
                                                        <td className="py-1.5 pr-3 text-slate-700">
                                                            {[
                                                                call.routing_capped ? text.routingFlags.capped : null,
                                                                call.routing_degraded
                                                                    ? text.routingFlags.degraded
                                                                    : null,
                                                                call.routing_escalated
                                                                    ? text.routingFlags.escalated
                                                                    : null,
                                                                call.fallback_used ? text.routingFlags.fallback : null,
                                                            ]
                                                                .filter(Boolean)
                                                                .join(', ') || '—'}
                                                        </td>
                                                        <td className="py-1.5 pr-3 text-slate-700">
                                                            {call.provider ?? '—'}
                                                        </td>
                                                        <td className="py-1.5 pr-3 text-slate-700">
                                                            {call.model ?? '—'}
                                                        </td>
                                                        <td className="py-1.5 pr-3 text-slate-700">
                                                            {call.finish_reason ?? '—'}
                                                        </td>
                                                        <td className="py-1.5 pr-3 text-slate-700">
                                                            {call.total_tokens ?? '—'}
                                                        </td>
                                                        <td className="py-1.5 pr-3 text-slate-700">
                                                            {call.latency_ms !== null ? `${call.latency_ms} ms` : '—'}
                                                        </td>
                                                        <td className="py-1.5 font-mono text-slate-700">
                                                            {call.request_id ?? '—'}
                                                        </td>
                                                    </tr>
                                                ))}
                                            </tbody>
                                        </table>
                                    </div>
                                )}
                            </section>

                            <section aria-labelledby={`tools-${run.id}`} className="space-y-2">
                                <h3
                                    id={`tools-${run.id}`}
                                    className="text-xs font-semibold tracking-wide text-slate-600 uppercase"
                                >
                                    {text.toolCallsTitle}
                                </h3>
                                {run.tool_calls.length === 0 ? (
                                    <p className="text-xs text-slate-600">{text.toolCallsEmpty}</p>
                                ) : (
                                    <ul className="space-y-2">
                                        {run.tool_calls.map((tc) => (
                                            <li
                                                key={tc.id}
                                                className="rounded border border-slate-200 bg-slate-50 p-3 text-xs text-slate-800"
                                            >
                                                <div className="flex flex-wrap items-center justify-between gap-2">
                                                    <span className="font-mono font-semibold text-slate-900">
                                                        {tc.tool_name}
                                                    </span>
                                                    <span className="rounded bg-white px-2 py-0.5 font-medium text-slate-700">
                                                        {text.outcomeLabels[tc.outcome] ?? tc.outcome}
                                                    </span>
                                                </div>
                                                <p className="mt-1 text-slate-700">
                                                    {text.toolArgsLabel}: <code>{JSON.stringify(tc.argument_ids)}</code>
                                                </p>
                                                {tc.cited_refs.length > 0 && (
                                                    <p className="mt-1 text-slate-700">
                                                        {text.toolRefsLabel}: <code>{tc.cited_refs.join(', ')}</code>
                                                    </p>
                                                )}
                                                {tc.touched_case_ids.length > 0 && (
                                                    <p className="mt-1 text-slate-700">
                                                        {text.toolCasesLabel}: {tc.touched_case_ids.join(', ')}
                                                    </p>
                                                )}
                                            </li>
                                        ))}
                                    </ul>
                                )}
                            </section>

                            {run.answer && (
                                <section
                                    aria-labelledby={`answer-${run.id}`}
                                    className="space-y-2 border-t border-slate-200 pt-4"
                                >
                                    <h3 id={`answer-${run.id}`} className="text-sm font-semibold text-slate-900">
                                        {text.answerTitle}
                                    </h3>
                                    <div
                                        className={`whitespace-pre-wrap rounded p-3 text-sm ${
                                            run.has_uncited_claims
                                                ? 'border border-amber-300 bg-amber-50 text-slate-900'
                                                : 'bg-slate-50 text-slate-800'
                                        }`}
                                    >
                                        {run.answer}
                                    </div>
                                    {run.citation_verification_unavailable && (
                                        <p
                                            role="note"
                                            className="rounded bg-slate-100 px-3 py-2 text-xs text-slate-700"
                                        >
                                            {text.citationVerificationUnavailable}
                                        </p>
                                    )}
                                    {run.has_uncited_claims && (
                                        <p
                                            role="note"
                                            className="rounded bg-amber-50 px-3 py-2 text-xs font-medium text-amber-900"
                                        >
                                            {text.uncitedHighlight}
                                        </p>
                                    )}
                                    {run.fabricated_citations.length > 0 && (
                                        <p
                                            role="alert"
                                            className="rounded bg-red-50 px-3 py-2 text-xs font-medium text-red-900"
                                        >
                                            {text.fabricatedNotice} {run.fabricated_citations.join(', ')}
                                        </p>
                                    )}
                                    {run.citations.length > 0 && (
                                        <ul className="flex flex-wrap gap-2 pt-1">
                                            {run.citations.map((citation) => (
                                                <li key={citation.ref_key}>
                                                    <Link
                                                        href={citation.href}
                                                        className="inline-block rounded border border-indigo-200 bg-indigo-50 px-2.5 py-1 text-xs font-medium text-indigo-800 hover:underline"
                                                    >
                                                        {citation.label}
                                                    </Link>
                                                </li>
                                            ))}
                                        </ul>
                                    )}
                                </section>
                            )}
                        </article>
                    ))}
                </div>
            </div>
        </ErpLayout>
    );
}
