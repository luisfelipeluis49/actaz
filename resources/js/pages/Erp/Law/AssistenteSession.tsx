import { Form, Head, Link, router } from '@inertiajs/react';
import { useEffect } from 'react';
import { assistenteText as text } from '../../../i18n/assistente';
import ErpLayout from '../../../layouts/ErpLayout';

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

interface RunItem {
    id: number;
    status: 'queued' | 'running' | 'completed' | 'partial' | 'failed';
    prompt: string;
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
}

interface Props {
    firm_name: string;
    ai_enabled: boolean;
    session: {
        id: number;
        title: string;
        legal_case_id: number | null;
        created_at: string;
    };
    runs: RunItem[];
}

export default function AssistenteSession({ firm_name, ai_enabled, session, runs }: Props) {
    const hasActiveRun = runs.some((r) => r.status === 'queued' || r.status === 'running');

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

                {ai_enabled && (
                    <section
                        aria-labelledby="followup-heading"
                        className="rounded-lg border border-slate-200 bg-white p-5"
                    >
                        <h2 id="followup-heading" className="mb-3 text-base font-semibold text-slate-900">
                            {text.followUpTitle}
                        </h2>
                        <Form
                            action={`/erp/juridico/agentes/${session.id}/runs`}
                            method="post"
                            className="flex flex-col gap-3"
                        >
                            {({ errors, processing }) => (
                                <>
                                    <textarea
                                        id="prompt"
                                        name="prompt"
                                        rows={2}
                                        required
                                        minLength={3}
                                        maxLength={4000}
                                        placeholder={text.promptPlaceholder}
                                        aria-label={text.promptLabel}
                                        className="w-full rounded-md border border-slate-400 bg-white px-3 py-2 text-sm focus-visible:outline-2 focus-visible:outline-indigo-700"
                                    />
                                    {errors.prompt && (
                                        <p role="alert" className="text-sm text-red-700">
                                            {errors.prompt}
                                        </p>
                                    )}
                                    <button
                                        type="submit"
                                        disabled={processing}
                                        className="self-start rounded-md bg-indigo-700 px-4 py-2 text-sm font-semibold text-white focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-700 disabled:opacity-60"
                                    >
                                        {processing ? text.submitting : text.followUpSubmit}
                                    </button>
                                </>
                            )}
                        </Form>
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
