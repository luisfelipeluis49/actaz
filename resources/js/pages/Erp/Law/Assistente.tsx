import { Head, Link, useForm } from '@inertiajs/react';
import AssistenteAttachments from '../../../components/AssistenteAttachments';
import { assistenteText as text } from '../../../i18n/assistente';
import ErpLayout from '../../../layouts/ErpLayout';

interface SessionItem {
    id: number;
    title: string;
    legal_case_id: number | null;
    created_at: string;
    updated_at: string;
}

interface CasePickerItem {
    id: number;
    label: string;
    is_sealed: boolean;
}

interface AuditSessionItem {
    id: number;
    user_id: number;
    legal_case_id: number | null;
    updated_at: string;
}

interface Props {
    firm_name: string;
    ai_enabled: boolean;
    sessions: SessionItem[];
    cases: CasePickerItem[];
    can_audit?: boolean;
    audit_sessions?: AuditSessionItem[];
}

export default function Assistente({
    firm_name,
    ai_enabled,
    sessions,
    cases,
    can_audit = false,
    audit_sessions = [],
}: Props) {
    const form = useForm({
        prompt: '',
        legal_case_id: '',
        routing_mode: 'automatico',
        attachments: [] as File[],
    });
    const selectedCase = cases.find((item) => String(item.id) === form.data.legal_case_id);
    const sealedSelected = Boolean(selectedCase?.is_sealed);
    return (
        <ErpLayout firmName={firm_name} title={text.title}>
            <Head title={text.title} />
            <div className="max-w-4xl space-y-6">
                <p className="text-sm text-slate-700">{text.subtitle}</p>
                <p className="rounded-md border border-slate-200 bg-slate-50 px-3 py-2 text-xs text-slate-700">
                    {text.readOnlyNotice}
                </p>

                {!ai_enabled ? (
                    <section
                        aria-labelledby="assistente-not-configured"
                        className="rounded-lg border border-amber-300 bg-amber-50 p-5 text-slate-900"
                    >
                        <h2 id="assistente-not-configured" className="text-base font-semibold">
                            {text.notConfiguredTitle}
                        </h2>
                        <p className="mt-2 text-sm text-slate-700">{text.notConfiguredBody}</p>
                        <Link
                            href="/adm/site-identity"
                            className="mt-3 inline-block text-sm font-semibold text-indigo-800 underline"
                        >
                            {text.configureLink}
                        </Link>
                    </section>
                ) : (
                    <section
                        aria-labelledby="new-session-heading"
                        className="rounded-lg border border-slate-200 bg-white p-5"
                    >
                        <h2 id="new-session-heading" className="mb-3 text-base font-semibold text-slate-900">
                            {text.newSessionTitle}
                        </h2>
                        <form
                            onSubmit={(event) => {
                                event.preventDefault();
                                form.transform(({ attachments, ...rest }) =>
                                    attachments.length > 0 ? { ...rest, attachments } : rest,
                                );
                                form.post('/erp/juridico/agentes', {
                                    forceFormData: form.data.attachments.length > 0,
                                    onSuccess: () => form.reset(),
                                });
                            }}
                            className="flex flex-col gap-4"
                        >
                            <div className="space-y-1">
                                <label htmlFor="prompt" className="block text-sm font-medium text-slate-900">
                                    {text.promptLabel}
                                </label>
                                <textarea
                                    id="prompt"
                                    name="prompt"
                                    rows={3}
                                    required
                                    minLength={3}
                                    maxLength={4000}
                                    value={form.data.prompt}
                                    onChange={(event) => form.setData('prompt', event.target.value)}
                                    placeholder={text.promptPlaceholder}
                                    aria-invalid={form.errors.prompt ? true : undefined}
                                    aria-describedby={form.errors.prompt ? 'prompt-error' : undefined}
                                    className="w-full rounded-md border border-slate-400 bg-white px-3 py-2 text-sm focus-visible:outline-2 focus-visible:outline-indigo-700"
                                />
                                {form.errors.prompt && (
                                    <p id="prompt-error" role="alert" className="text-sm text-red-700">
                                        {form.errors.prompt}
                                    </p>
                                )}
                            </div>
                            <div className="space-y-1">
                                <label htmlFor="legal_case_id" className="block text-sm font-medium text-slate-900">
                                    {text.caseLabel}
                                </label>
                                <select
                                    id="legal_case_id"
                                    name="legal_case_id"
                                    value={form.data.legal_case_id}
                                    onChange={(event) => {
                                        const nextId = event.target.value;
                                        const nextCase = cases.find((item) => String(item.id) === nextId);
                                        form.setData((prev) => ({
                                            ...prev,
                                            legal_case_id: nextId,
                                            attachments: nextCase?.is_sealed ? [] : prev.attachments,
                                        }));
                                    }}
                                    className="w-full rounded-md border border-slate-400 bg-white px-3 py-2 text-sm focus-visible:outline-2 focus-visible:outline-indigo-700"
                                >
                                    <option value="">{text.caseNone}</option>
                                    {cases.map((item) => (
                                        <option key={item.id} value={String(item.id)}>
                                            {item.label}
                                        </option>
                                    ))}
                                </select>
                            </div>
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
                                sealedBlocked={sealedSelected}
                                error={form.errors.attachments}
                            />
                            <button
                                type="submit"
                                disabled={form.processing}
                                className="self-start rounded-md bg-indigo-700 px-4 py-2 text-sm font-semibold text-white focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-700 disabled:opacity-60"
                            >
                                {form.processing ? text.submitting : text.submitSession}
                            </button>
                        </form>
                    </section>
                )}

                <section aria-labelledby="sessions-heading" className="rounded-lg border border-slate-200 bg-white p-5">
                    <h2 id="sessions-heading" className="mb-3 text-base font-semibold text-slate-900">
                        {text.sessionsTitle}
                    </h2>
                    {sessions.length === 0 ? (
                        <p className="text-sm text-slate-600">{text.noSessions}</p>
                    ) : (
                        <ul className="divide-y divide-slate-200">
                            {sessions.map((session) => (
                                <li key={session.id} className="flex items-center justify-between gap-4 py-3">
                                    <div>
                                        <Link
                                            href={`/erp/juridico/agentes/${session.id}`}
                                            className="font-medium text-indigo-800 hover:underline"
                                        >
                                            {session.title}
                                        </Link>
                                        {session.legal_case_id !== null && (
                                            <p className="text-xs text-slate-600">
                                                {text.linkedCase}
                                                {session.legal_case_id}
                                            </p>
                                        )}
                                    </div>
                                    <Link
                                        href={`/erp/juridico/agentes/${session.id}`}
                                        className="text-sm font-medium text-indigo-700 hover:underline"
                                    >
                                        {text.openSession}
                                    </Link>
                                </li>
                            ))}
                        </ul>
                    )}
                </section>

                {can_audit && audit_sessions.length > 0 && (
                    <section
                        aria-labelledby="audit-sessions-heading"
                        className="rounded-lg border border-slate-200 bg-white p-5"
                    >
                        <h2 id="audit-sessions-heading" className="mb-1 text-base font-semibold text-slate-900">
                            {text.firmAuditTitle}
                        </h2>
                        <p className="mb-3 text-xs text-slate-600">{text.firmAuditHint}</p>
                        <ul className="divide-y divide-slate-200">
                            {audit_sessions.map((item) => (
                                <li key={item.id} className="flex items-center justify-between gap-4 py-2.5 text-sm">
                                    <span className="text-slate-800">
                                        {text.sessionLabel}
                                        {item.id} · {text.userLabel}
                                        {item.user_id}
                                        {item.legal_case_id !== null && ` · ${text.linkedCase}${item.legal_case_id}`}
                                    </span>
                                    <Link
                                        href={`/erp/juridico/agentes/${item.id}/auditoria`}
                                        className="font-medium text-indigo-700 hover:underline"
                                    >
                                        {text.openAudit}
                                    </Link>
                                </li>
                            ))}
                        </ul>
                    </section>
                )}
            </div>
        </ErpLayout>
    );
}
