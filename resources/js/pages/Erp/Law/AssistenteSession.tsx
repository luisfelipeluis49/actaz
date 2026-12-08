import { Head, Link, router, useForm, usePage } from '@inertiajs/react';
import { useEffect, useState } from 'react';
import AssistenteAttachments from '../../../components/AssistenteAttachments';
import { assistenteText as text } from '../../../i18n/assistente';
import { vaultPtBR } from '../../../i18n/vault';
import ErpLayout from '../../../layouts/ErpLayout';

function payloadText(value: unknown, fallback = '—'): string {
    if (typeof value === 'string') {
        return value;
    }
    if (typeof value === 'number' || typeof value === 'boolean') {
        return String(value);
    }
    return fallback;
}

interface CitationItem {
    ref_key: string;
    kind: string;
    id: number;
    label: string;
    href: string;
}

interface SubtaskItem {
    id: number;
    agent_type: string;
    agent_label: string;
    status: 'queued' | 'running' | 'done' | 'failed';
    objective: string;
    output: string | null;
    error_message: string | null;
    steps_used: number;
    tokens_used: number;
}

interface PlanStepItem {
    agent_type: string;
    agent_label?: string;
    objective: string;
}

interface ProposalItem {
    id: number;
    agent_type: string;
    agent_label: string;
    kind: string;
    status: 'pending' | 'approved' | 'rejected';
    title: string;
    legal_case_id: number | null;
    payload: Record<string, unknown>;
    executed_record_type: string | null;
    executed_record_id: number | null;
    created_at: string;
    decided_at: string | null;
}

interface AttachmentItem {
    id: number;
    vault_document_id: number;
    mime_type: string;
    size_bytes: number;
}

interface RunItem {
    id: number;
    status: 'queued' | 'aguardando_aprovacao' | 'running' | 'completed' | 'partial' | 'failed' | 'cancelled';
    prompt: string;
    plan_revision: number;
    plan: PlanStepItem[];
    proposals: ProposalItem[];
    answer: string | null;
    citations: CitationItem[];
    has_uncited_claims: boolean;
    fabricated_citations?: string[];
    error_code: string | null;
    tokens_used: number;
    token_budget: number;
    created_at: string;
    finished_at: string | null;
    subtasks: SubtaskItem[];
    attachments?: AttachmentItem[];
}

interface AgentTypeOption {
    value: string;
    label: string;
}

interface Props {
    firm_name: string;
    ai_enabled: boolean;
    agent_types: AgentTypeOption[];
    session: {
        id: number;
        title: string;
        legal_case_id: number | null;
        is_sealed?: boolean;
        created_at: string;
    };
    runs: RunItem[];
}

export default function AssistenteSession({ firm_name, ai_enabled, agent_types, session, runs }: Props) {
    const { status, errors } = usePage<{
        status?: string | null;
        errors?: Record<string, string>;
    }>().props;
    const hasActiveRun = runs.some((r) => r.status === 'queued' || r.status === 'running');
    const form = useForm({
        prompt: '',
        routing_mode: 'automatico',
        attachments: [] as File[],
    });

    useEffect(() => {
        if (!hasActiveRun) {
            return;
        }
        const timer = window.setInterval(() => {
            router.reload({ only: ['runs'] });
        }, 2000);
        return () => window.clearInterval(timer);
    }, [hasActiveRun]);

    return (
        <ErpLayout firmName={firm_name} title={session.title}>
            <Head title={`${text.title} — ${session.title}`} />
            <div className="max-w-4xl space-y-6">
                <div className="flex flex-wrap items-center justify-between gap-2">
                    <Link href="/erp/juridico/agentes" className="text-sm font-medium text-indigo-800 hover:underline">
                        ← {text.backToList}
                    </Link>
                    <div className="flex items-center gap-4">
                        {session.legal_case_id !== null && (
                            <Link
                                href={`/erp/juridico/cases/${session.legal_case_id}`}
                                className="text-sm font-medium text-slate-700 underline"
                            >
                                {text.linkedCase}
                                {session.legal_case_id}
                            </Link>
                        )}
                        <Link
                            href={`/erp/juridico/agentes/${session.id}/auditoria`}
                            className="rounded-md border border-slate-300 bg-white px-3 py-1.5 text-sm font-medium text-slate-800 hover:bg-slate-50"
                        >
                            {text.auditLink}
                        </Link>
                    </div>
                </div>

                {status && (
                    <div
                        role="status"
                        className="rounded-md border border-emerald-200 bg-emerald-50 px-4 py-2 text-sm text-emerald-900"
                    >
                        {status}
                    </div>
                )}
                {errors?.plan && (
                    <p
                        role="alert"
                        className="rounded-md border border-red-200 bg-red-50 px-4 py-2 text-sm text-red-800"
                    >
                        {errors.plan}
                    </p>
                )}
                {errors?.proposal && (
                    <p
                        role="alert"
                        className="rounded-md border border-red-200 bg-red-50 px-4 py-2 text-sm text-red-800"
                    >
                        {errors.proposal}
                    </p>
                )}

                {ai_enabled && (
                    <section
                        aria-labelledby="followup-heading"
                        className="rounded-lg border border-slate-200 bg-white p-5"
                    >
                        <h2 id="followup-heading" className="mb-3 text-base font-semibold text-slate-900">
                            {text.followUpTitle}
                        </h2>
                        <form
                            onSubmit={(event) => {
                                event.preventDefault();
                                form.transform(({ attachments, ...rest }) =>
                                    attachments.length > 0 ? { ...rest, attachments } : rest,
                                );
                                form.post(`/erp/juridico/agentes/${session.id}/runs`, {
                                    forceFormData: form.data.attachments.length > 0,
                                    onSuccess: () => form.reset(),
                                });
                            }}
                            className="flex flex-col gap-3"
                        >
                            <textarea
                                id="prompt"
                                name="prompt"
                                rows={2}
                                required
                                minLength={3}
                                maxLength={4000}
                                value={form.data.prompt}
                                onChange={(event) => form.setData('prompt', event.target.value)}
                                placeholder={text.promptPlaceholder}
                                aria-label={text.promptLabel}
                                className="w-full rounded-md border border-slate-400 bg-white px-3 py-2 text-sm focus-visible:outline-2 focus-visible:outline-indigo-700"
                            />
                            {form.errors.prompt && (
                                <p role="alert" className="text-sm text-red-700">
                                    {form.errors.prompt}
                                </p>
                            )}
                            <div className="space-y-1">
                                <label htmlFor="routing_mode" className="block text-sm font-medium text-slate-900">
                                    {text.routingModeLabel}
                                </label>
                                <select
                                    id="routing_mode"
                                    name="routing_mode"
                                    value={form.data.routing_mode}
                                    onChange={(event) => form.setData('routing_mode', event.target.value)}
                                    className="w-full rounded-md border border-slate-400 bg-white px-3 py-2 text-sm focus-visible:outline-2 focus-visible:outline-indigo-700"
                                >
                                    {text.routingModeOptions.map((option) => (
                                        <option key={option.value} value={option.value}>
                                            {option.label}
                                        </option>
                                    ))}
                                </select>
                            </div>
                            <AssistenteAttachments
                                files={form.data.attachments}
                                onChange={(files) => form.setData('attachments', files)}
                                disabled={form.processing}
                                sealedBlocked={Boolean(session.is_sealed)}
                                error={form.errors.attachments}
                            />
                            <button
                                type="submit"
                                disabled={form.processing}
                                className="self-start rounded-md bg-indigo-700 px-4 py-2 text-sm font-semibold text-white focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-700 disabled:opacity-60"
                            >
                                {form.processing ? text.submitting : text.followUpSubmit}
                            </button>
                        </form>
                    </section>
                )}

                <div className="space-y-4">
                    {runs.map((run) => (
                        <article key={run.id} className="space-y-4 rounded-lg border border-slate-200 bg-white p-5">
                            <div className="flex items-start justify-between gap-4">
                                <p className="font-medium text-slate-900">{run.prompt}</p>
                                <span className="shrink-0 rounded-full bg-slate-100 px-2.5 py-0.5 text-xs font-semibold text-slate-800">
                                    {text.runStatus[run.status] ?? run.status}
                                </span>
                            </div>

                            {run.status === 'aguardando_aprovacao' && (
                                <PlanReviewPanel sessionId={session.id} run={run} agentTypes={agent_types} />
                            )}

                            {run.status === 'cancelled' && (
                                <p className="rounded bg-slate-100 px-3 py-2 text-xs text-slate-700">
                                    {text.planReview.cancelledNotice}
                                </p>
                            )}

                            {run.attachments && run.attachments.length > 0 && (
                                <div>
                                    <h3 className="mb-1 text-xs font-semibold tracking-wide text-slate-600 uppercase">
                                        {text.attachedFilesTitle}
                                    </h3>
                                    <ul className="flex flex-wrap gap-2">
                                        {run.attachments.map((att) => (
                                            <li
                                                key={att.id}
                                                className="rounded border border-slate-200 bg-slate-50 px-2 py-1 text-xs text-slate-800"
                                            >
                                                #{att.vault_document_id} · {att.mime_type} (
                                                {Math.max(1, Math.round(att.size_bytes / 1024))} KB)
                                            </li>
                                        ))}
                                    </ul>
                                </div>
                            )}

                            {run.subtasks.length > 0 && (
                                <div>
                                    <h3 className="mb-2 text-xs font-semibold tracking-wide text-slate-600 uppercase">
                                        {text.subtasksTitle}
                                    </h3>
                                    <ul className="grid gap-2 sm:grid-cols-2">
                                        {run.subtasks.map((st) => (
                                            <li
                                                key={st.id}
                                                className="rounded-md border border-slate-200 bg-slate-50 p-3 text-sm"
                                            >
                                                <div className="flex items-center justify-between gap-2">
                                                    <span className="font-semibold text-slate-900">
                                                        {st.agent_label}
                                                    </span>
                                                    <span className="text-xs font-medium text-slate-700">
                                                        {text.subtaskStatus[st.status] ?? st.status}
                                                    </span>
                                                </div>
                                                <p className="mt-1 text-xs text-slate-700">{st.objective}</p>
                                                {st.error_message && (
                                                    <p className="mt-1 text-xs text-red-700">{st.error_message}</p>
                                                )}
                                            </li>
                                        ))}
                                    </ul>
                                </div>
                            )}

                            {run.proposals.length > 0 && (
                                <section className="space-y-2 border-t border-slate-200 pt-3">
                                    <h3 className="text-sm font-semibold text-slate-900">{text.proposals.title}</h3>
                                    <p className="text-xs text-slate-600">{text.proposals.subtitle}</p>
                                    <ul className="space-y-2">
                                        {run.proposals.map((proposal) => (
                                            <li
                                                key={proposal.id}
                                                className="rounded-md border border-slate-200 bg-slate-50 p-3 text-sm"
                                            >
                                                <div className="flex flex-wrap items-center justify-between gap-2">
                                                    <div>
                                                        <span className="font-semibold text-slate-900">
                                                            {proposal.title}
                                                        </span>
                                                        <span className="ml-2 text-xs text-slate-600">
                                                            ({text.proposals.kinds[proposal.kind] ?? proposal.kind} ·{' '}
                                                            {proposal.agent_label})
                                                        </span>
                                                    </div>
                                                    <span className="rounded-full bg-white px-2 py-0.5 text-xs font-medium text-slate-700 border border-slate-200">
                                                        {text.proposals.status[proposal.status] ?? proposal.status}
                                                    </span>
                                                </div>
                                                {proposal.kind === 'importar_arquivo_externo' && (
                                                    <div className="mt-2 rounded border border-slate-200 bg-white px-2.5 py-2 text-xs text-slate-700">
                                                        <p className="font-medium text-slate-800">
                                                            {text.proposals.externalImportDetails.approvalWarning}
                                                        </p>
                                                        <dl className="mt-1 grid gap-x-4 gap-y-0.5 sm:grid-cols-2">
                                                            <div>
                                                                <dt className="inline font-medium">
                                                                    {
                                                                        text.proposals.externalImportDetails.driveLabel
                                                                    }{' '}
                                                                </dt>
                                                                <dd className="inline font-mono">
                                                                    {payloadText(proposal.payload.drive_id)}
                                                                </dd>
                                                            </div>
                                                            <div>
                                                                <dt className="inline font-medium">
                                                                    {
                                                                        text.proposals.externalImportDetails.itemLabel
                                                                    }{' '}
                                                                </dt>
                                                                <dd className="inline font-mono">
                                                                    {payloadText(proposal.payload.item_id)}
                                                                </dd>
                                                            </div>
                                                            <div>
                                                                <dt className="inline font-medium">
                                                                    {
                                                                        text.proposals.externalImportDetails.kindLabel
                                                                    }{' '}
                                                                </dt>
                                                                <dd className="inline">
                                                                    {vaultPtBR.kindLabels[
                                                                        payloadText(proposal.payload.kind, 'other')
                                                                    ] ?? payloadText(proposal.payload.kind, 'other')}
                                                                </dd>
                                                            </div>
                                                            {(proposal.payload.legal_case_id != null ||
                                                                proposal.payload.contact_id != null) && (
                                                                <div>
                                                                    {proposal.payload.legal_case_id != null && (
                                                                        <span>
                                                                            {
                                                                                text.proposals.externalImportDetails
                                                                                    .caseLabel
                                                                            }
                                                                            {payloadText(
                                                                                proposal.payload.legal_case_id,
                                                                            )}
                                                                        </span>
                                                                    )}
                                                                    {proposal.payload.legal_case_id != null &&
                                                                        proposal.payload.contact_id != null &&
                                                                        ' · '}
                                                                    {proposal.payload.contact_id != null && (
                                                                        <span>
                                                                            {
                                                                                text.proposals.externalImportDetails
                                                                                    .contactLabel
                                                                            }
                                                                            {payloadText(proposal.payload.contact_id)}
                                                                        </span>
                                                                    )}
                                                                </div>
                                                            )}
                                                        </dl>
                                                    </div>
                                                )}
                                                {proposal.executed_record_type && proposal.executed_record_id && (
                                                    <p className="mt-1 text-xs text-emerald-800">
                                                        {text.proposals.executedRecord} {proposal.executed_record_type}{' '}
                                                        #{proposal.executed_record_id}
                                                    </p>
                                                )}
                                                {proposal.status === 'pending' && (
                                                    <div className="mt-2 flex flex-wrap gap-2">
                                                        <button
                                                            type="button"
                                                            onClick={() =>
                                                                router.post(
                                                                    `/erp/juridico/agentes/${session.id}/propostas/${proposal.id}/aprovar`,
                                                                    {},
                                                                    { preserveScroll: true },
                                                                )
                                                            }
                                                            className="rounded-md bg-emerald-700 px-3 py-1.5 text-xs font-semibold text-white focus-visible:outline-2 focus-visible:outline-emerald-700"
                                                        >
                                                            {text.proposals.approve}
                                                        </button>
                                                        <button
                                                            type="button"
                                                            onClick={() =>
                                                                router.post(
                                                                    `/erp/juridico/agentes/${session.id}/propostas/${proposal.id}/rejeitar`,
                                                                    {},
                                                                    { preserveScroll: true },
                                                                )
                                                            }
                                                            className="rounded-md border border-slate-400 bg-white px-3 py-1.5 text-xs font-semibold text-slate-800 focus-visible:outline-2 focus-visible:outline-slate-700"
                                                        >
                                                            {text.proposals.reject}
                                                        </button>
                                                    </div>
                                                )}
                                            </li>
                                        ))}
                                    </ul>
                                </section>
                            )}

                            {run.answer && (
                                <div className="space-y-2 border-t border-slate-200 pt-3">
                                    <h3 className="text-sm font-semibold text-slate-900">{text.answerTitle}</h3>
                                    <div className="whitespace-pre-wrap text-sm text-slate-800">{run.answer}</div>
                                    {run.has_uncited_claims && (
                                        <p role="note" className="rounded bg-amber-50 px-3 py-2 text-xs text-amber-900">
                                            {text.uncitedNotice}
                                        </p>
                                    )}
                                    {run.fabricated_citations && run.fabricated_citations.length > 0 && (
                                        <p role="alert" className="rounded bg-red-50 px-3 py-2 text-xs text-red-900">
                                            {text.fabricatedNotice} {run.fabricated_citations.join(', ')}
                                        </p>
                                    )}
                                    {run.citations.length > 0 && (
                                        <div className="pt-2">
                                            <h4 className="text-xs font-semibold text-slate-600 uppercase">
                                                {text.citationsTitle}
                                            </h4>
                                            <ul className="mt-1 flex flex-wrap gap-2">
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
                                        </div>
                                    )}
                                </div>
                            )}

                            {run.error_code && !run.answer && (
                                <p role="alert" className="text-sm text-red-700">
                                    {text.runErrors[run.error_code] ?? text.runErrorFallback}
                                </p>
                            )}
                        </article>
                    ))}
                </div>
            </div>
        </ErpLayout>
    );
}

function PlanReviewPanel({
    sessionId,
    run,
    agentTypes,
}: {
    sessionId: number;
    run: RunItem;
    agentTypes: AgentTypeOption[];
}) {
    const [steps, setSteps] = useState<PlanStepItem[]>(() =>
        run.plan.map((item) => ({ agent_type: item.agent_type, objective: item.objective })),
    );
    const [busy, setBusy] = useState(false);

    useEffect(() => {
        setSteps(run.plan.map((item) => ({ agent_type: item.agent_type, objective: item.objective })));
    }, [run.plan_revision, run.plan]);

    const moveStep = (index: number, delta: number) => {
        const target = index + delta;
        if (target < 0 || target >= steps.length) {
            return;
        }
        const next = [...steps];
        const [moved] = next.splice(index, 1);
        next.splice(target, 0, moved);
        setSteps(next);
    };

    const removeStep = (index: number) => {
        if (steps.length <= 1) {
            return;
        }
        setSteps(steps.filter((_, i) => i !== index));
    };

    const addStep = () => {
        if (steps.length >= 4 || agentTypes.length === 0) {
            return;
        }
        setSteps([...steps, { agent_type: agentTypes[0].value, objective: '' }]);
    };

    const savePlan = () => {
        router.put(
            `/erp/juridico/agentes/${sessionId}/runs/${run.id}/plan`,
            {
                plan_revision: run.plan_revision,
                subtasks: steps.map((s) => ({ agent_type: s.agent_type, objective: s.objective })),
            } as never,
            {
                preserveScroll: true,
                onStart: () => setBusy(true),
                onFinish: () => setBusy(false),
            },
        );
    };

    const approvePlan = () => {
        router.post(
            `/erp/juridico/agentes/${sessionId}/runs/${run.id}/plan/aprovar`,
            { plan_revision: run.plan_revision },
            {
                preserveScroll: true,
                onStart: () => setBusy(true),
                onFinish: () => setBusy(false),
            },
        );
    };

    const cancelPlan = () => {
        router.post(
            `/erp/juridico/agentes/${sessionId}/runs/${run.id}/plan/cancelar`,
            { plan_revision: run.plan_revision },
            {
                preserveScroll: true,
                onStart: () => setBusy(true),
                onFinish: () => setBusy(false),
            },
        );
    };

    return (
        <section className="space-y-3 rounded-md border border-indigo-200 bg-indigo-50/40 p-4">
            <div className="flex flex-wrap items-center justify-between gap-2">
                <div>
                    <h3 className="text-sm font-semibold text-slate-900">{text.planReview.title}</h3>
                    <p className="text-xs text-slate-700">{text.planReview.subtitle}</p>
                </div>
                <span className="text-xs font-medium text-slate-600">
                    {text.planReview.revisionLabel} #{run.plan_revision}
                </span>
            </div>

            <div className="space-y-3">
                {steps.map((step, index) => (
                    <div key={index} className="space-y-2 rounded-md border border-slate-200 bg-white p-3">
                        <div className="flex flex-wrap items-center justify-between gap-2">
                            <label className="flex items-center gap-2 text-xs font-medium text-slate-700">
                                <span>{text.planReview.agentTypeLabel}</span>
                                <select
                                    value={step.agent_type}
                                    onChange={(e) => {
                                        const next = [...steps];
                                        next[index] = { ...next[index], agent_type: e.target.value };
                                        setSteps(next);
                                    }}
                                    className="rounded border border-slate-400 bg-white px-2 py-1 text-xs"
                                >
                                    {agentTypes.map((opt) => (
                                        <option key={opt.value} value={opt.value}>
                                            {opt.label}
                                        </option>
                                    ))}
                                </select>
                            </label>
                            <div className="flex items-center gap-1">
                                <button
                                    type="button"
                                    disabled={busy || index === 0}
                                    onClick={() => moveStep(index, -1)}
                                    className="rounded border border-slate-300 px-2 py-1 text-xs text-slate-700 disabled:opacity-40"
                                >
                                    {text.planReview.moveUp}
                                </button>
                                <button
                                    type="button"
                                    disabled={busy || index === steps.length - 1}
                                    onClick={() => moveStep(index, 1)}
                                    className="rounded border border-slate-300 px-2 py-1 text-xs text-slate-700 disabled:opacity-40"
                                >
                                    {text.planReview.moveDown}
                                </button>
                                <button
                                    type="button"
                                    disabled={busy || steps.length <= 1}
                                    onClick={() => removeStep(index)}
                                    className="rounded border border-red-300 px-2 py-1 text-xs text-red-700 disabled:opacity-40"
                                >
                                    {text.planReview.remove}
                                </button>
                            </div>
                        </div>
                        <textarea
                            rows={2}
                            value={step.objective}
                            aria-label={`${text.planReview.objectiveLabel} ${index + 1}`}
                            onChange={(e) => {
                                const next = [...steps];
                                next[index] = { ...next[index], objective: e.target.value };
                                setSteps(next);
                            }}
                            className="w-full rounded border border-slate-400 bg-white px-2.5 py-1.5 text-xs focus-visible:outline-2 focus-visible:outline-indigo-700"
                        />
                    </div>
                ))}
            </div>

            <div className="flex flex-wrap items-center gap-2 pt-1">
                {steps.length < 4 && (
                    <button
                        type="button"
                        disabled={busy}
                        onClick={addStep}
                        className="rounded-md border border-slate-400 bg-white px-3 py-1.5 text-xs font-semibold text-slate-800"
                    >
                        {text.planReview.addSubtask}
                    </button>
                )}
                <button
                    type="button"
                    disabled={busy}
                    onClick={savePlan}
                    className="rounded-md border border-indigo-700 bg-white px-3 py-1.5 text-xs font-semibold text-indigo-800"
                >
                    {text.planReview.savePlan}
                </button>
                <button
                    type="button"
                    disabled={busy}
                    onClick={approvePlan}
                    className="rounded-md bg-indigo-700 px-3 py-1.5 text-xs font-semibold text-white"
                >
                    {text.planReview.approveAndRun}
                </button>
                <button
                    type="button"
                    disabled={busy}
                    onClick={cancelPlan}
                    className="rounded-md border border-red-700 bg-white px-3 py-1.5 text-xs font-semibold text-red-700"
                >
                    {text.planReview.cancelPlan}
                </button>
            </div>
        </section>
    );
}
