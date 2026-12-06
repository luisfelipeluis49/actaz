import { Head, router, usePage } from '@inertiajs/react';
import { useState, type FormEvent } from 'react';
import ErpLayout from '../../../layouts/ErpLayout';
import { formatTimestampBR } from '../../../i18n/cases';
import { vaultPtBR as t } from '../../../i18n/vault';

interface RetentionPolicyRow {
    document_kind: string;
    retention_years: number;
    legal_floor_years: number;
}

interface DueDocumentItem {
    id: number;
    title: string;
    kind: string;
    lifecycle_state: string;
    sha256: string;
    retention_ends_on: string;
    legal_hold: boolean;
    legal_case_id: number | null;
    blocked_reason: string | null;
    pending_request_id: number | null;
}

interface DisposalRequestView {
    id: number;
    status: string;
    reason: string;
    requested_by_name: string | null;
    decided_by_name: string | null;
    decision_note: string | null;
    decided_at: string | null;
    revision: number;
    can_decide: boolean;
    created_at: string;
    items: { document_id: number; sha256: string }[];
}

interface DisposalTermView {
    id: number;
    disposal_request_id: number;
    requested_by_name: string | null;
    approved_by_name: string | null;
    reason: string;
    items: { document_id: number; sha256: string; kind: string }[];
    disposed_at: string;
}

interface Props {
    firm: { id: number; name: string };
    due_documents: DueDocumentItem[];
    requests: DisposalRequestView[];
    terms: DisposalTermView[];
    policies: RetentionPolicyRow[];
}

export default function DocumentDisposal({ firm, due_documents, requests, terms, policies }: Props) {
    const { status, errors: pageErrors } = usePage<{ status?: string; errors?: Record<string, string> }>().props;
    const [selectedIds, setSelectedIds] = useState<number[]>([]);
    const [reason, setReason] = useState('');
    const [policyYears, setPolicyYears] = useState<Record<string, number>>(() =>
        Object.fromEntries(policies.map((p) => [p.document_kind, p.retention_years])),
    );

    const toggleId = (id: number) => {
        setSelectedIds((prev) => (prev.includes(id) ? prev.filter((item) => item !== id) : [...prev, id]));
    };

    const submitRequest = (event: FormEvent) => {
        event.preventDefault();
        router.post('/adm/eliminacao-documentos/solicitar', {
            document_ids: selectedIds,
            reason,
        });
    };

    const savePolicy = (kind: string) => {
        router.post('/adm/eliminacao-documentos/politicas', {
            document_kind: kind,
            retention_years: policyYears[kind],
        });
    };

    return (
        <ErpLayout firmName={firm.name} title={t.disposalPageTitle}>
            <Head title={`${t.disposalPageTitle} — ActaZ`} />

            {typeof status === 'string' && (
                <div
                    role="status"
                    className="mb-5 rounded-lg border border-emerald-200 bg-emerald-50 px-4 py-3 text-sm text-emerald-800"
                >
                    {status}
                </div>
            )}

            {pageErrors && Object.values(pageErrors).length > 0 && (
                <div
                    role="alert"
                    className="mb-5 rounded-lg border border-red-200 bg-red-50 px-4 py-3 text-sm text-red-800"
                >
                    {Object.values(pageErrors)[0]}
                </div>
            )}

            <p className="mb-6 max-w-3xl text-sm leading-6 text-slate-600">{t.disposalPageDescription}</p>

            <section className="mb-8 rounded-xl border border-slate-200 bg-white p-5 shadow-sm">
                <h2 className="mb-4 text-base font-semibold text-slate-900">{t.retentionPoliciesTitle}</h2>
                <div className="grid gap-3 md:grid-cols-3">
                    {policies.map((policy) => (
                        <div key={policy.document_kind} className="rounded-lg border border-slate-200 p-3">
                            <p className="text-sm font-medium text-slate-900">
                                {t.kindLabels[policy.document_kind] ?? policy.document_kind}
                            </p>
                            <p className="text-xs text-slate-500">{t.legalFloorLabel(policy.legal_floor_years)}</p>
                            <div className="mt-2 flex items-center gap-2">
                                <label htmlFor={`policy-${policy.document_kind}`} className="sr-only">
                                    {t.retentionYearsLabel}
                                </label>
                                <input
                                    id={`policy-${policy.document_kind}`}
                                    type="number"
                                    min={policy.legal_floor_years}
                                    max={100}
                                    value={policyYears[policy.document_kind] ?? policy.retention_years}
                                    onChange={(e) =>
                                        setPolicyYears((prev) => ({
                                            ...prev,
                                            [policy.document_kind]: Number(e.target.value),
                                        }))
                                    }
                                    className="w-20 rounded-md border border-slate-300 px-2 py-1 text-sm text-slate-900"
                                />
                                <button
                                    type="button"
                                    onClick={() => savePolicy(policy.document_kind)}
                                    className="rounded-md bg-indigo-700 px-3 py-1 text-xs font-semibold text-white hover:bg-indigo-800"
                                >
                                    {t.savePolicy}
                                </button>
                            </div>
                        </div>
                    ))}
                </div>
            </section>

            <section className="mb-8 rounded-xl border border-slate-200 bg-white p-5 shadow-sm">
                <h2 className="mb-4 text-base font-semibold text-slate-900">{t.dueQueueTitle}</h2>
                {due_documents.length === 0 ? (
                    <p className="text-sm text-slate-600">{t.dueQueueEmpty}</p>
                ) : (
                    <form onSubmit={submitRequest} className="space-y-4">
                        <ul className="divide-y divide-slate-200">
                            {due_documents.map((doc) => {
                                const disabled = Boolean(doc.blocked_reason || doc.pending_request_id);
                                return (
                                    <li key={doc.id} className="flex items-start justify-between gap-4 py-3">
                                        <div className="flex items-start gap-3">
                                            <input
                                                id={`due-${doc.id}`}
                                                type="checkbox"
                                                disabled={disabled}
                                                checked={selectedIds.includes(doc.id)}
                                                onChange={() => toggleId(doc.id)}
                                                className="mt-1 h-4 w-4 rounded border-slate-300"
                                            />
                                            <label htmlFor={`due-${doc.id}`} className="text-sm">
                                                <span className="font-medium text-slate-900">{doc.title}</span>
                                                <span className="block text-xs text-slate-500">
                                                    {t.kindLabels[doc.kind] ?? doc.kind} ·{' '}
                                                    {t.retentionEndsOn(doc.retention_ends_on)} · SHA-256:{' '}
                                                    {doc.sha256.slice(0, 12)}…
                                                </span>
                                                {doc.blocked_reason && (
                                                    <span className="block text-xs text-amber-800">
                                                        {doc.blocked_reason}
                                                    </span>
                                                )}
                                                {doc.pending_request_id && (
                                                    <span className="block text-xs text-indigo-700">
                                                        Solicitação #{doc.pending_request_id} pendente
                                                    </span>
                                                )}
                                            </label>
                                        </div>
                                    </li>
                                );
                            })}
                        </ul>
                        <div>
                            <label htmlFor="disposal-reason" className="mb-1 block text-sm font-medium text-slate-700">
                                {t.disposalReasonLabel}
                            </label>
                            <input
                                id="disposal-reason"
                                required
                                value={reason}
                                onChange={(e) => setReason(e.target.value)}
                                className="w-full rounded-lg border border-slate-300 px-3 py-2 text-sm text-slate-900"
                            />
                        </div>
                        <button
                            type="submit"
                            disabled={selectedIds.length === 0 || !reason.trim()}
                            className="rounded-lg bg-red-700 px-4 py-2 text-sm font-semibold text-white hover:bg-red-800 disabled:opacity-50"
                        >
                            {t.requestDisposal}
                        </button>
                    </form>
                )}
            </section>

            <section className="mb-8 rounded-xl border border-slate-200 bg-white p-5 shadow-sm">
                <h2 className="mb-4 text-base font-semibold text-slate-900">{t.disposalRequestsTitle}</h2>
                {requests.length === 0 ? (
                    <p className="text-sm text-slate-600">{t.disposalRequestsEmpty}</p>
                ) : (
                    <ul className="divide-y divide-slate-200">
                        {requests.map((req) => (
                            <li key={req.id} className="flex flex-wrap items-center justify-between gap-4 py-3">
                                <div>
                                    <p className="text-sm font-medium text-slate-900">
                                        Solicitação #{req.id} · {req.status} · {req.items.length} documento(s)
                                    </p>
                                    <p className="text-xs text-slate-600">
                                        Solicitante: {req.requested_by_name ?? '—'} · Motivo: {req.reason}
                                    </p>
                                </div>
                                {req.can_decide && (
                                    <div className="flex items-center gap-2">
                                        <button
                                            type="button"
                                            onClick={() =>
                                                router.post(`/adm/eliminacao-documentos/${req.id}/aprovar`, {
                                                    expected_revision: req.revision,
                                                })
                                            }
                                            className="rounded-md bg-red-700 px-3 py-1.5 text-xs font-semibold text-white hover:bg-red-800"
                                        >
                                            {t.approveDisposal}
                                        </button>
                                        <button
                                            type="button"
                                            onClick={() =>
                                                router.post(`/adm/eliminacao-documentos/${req.id}/rejeitar`, {
                                                    expected_revision: req.revision,
                                                })
                                            }
                                            className="rounded-md border border-slate-300 px-3 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-50"
                                        >
                                            {t.rejectDisposal}
                                        </button>
                                    </div>
                                )}
                            </li>
                        ))}
                    </ul>
                )}
            </section>

            <section className="rounded-xl border border-slate-200 bg-white p-5 shadow-sm">
                <h2 className="mb-4 text-base font-semibold text-slate-900">{t.disposalTermsTitle}</h2>
                {terms.length === 0 ? (
                    <p className="text-sm text-slate-600">{t.disposalTermsEmpty}</p>
                ) : (
                    <ul className="divide-y divide-slate-200">
                        {terms.map((term) => (
                            <li key={term.id} className="py-3 text-sm">
                                <p className="font-medium text-slate-900">
                                    Termo #{term.id} · {formatTimestampBR(term.disposed_at)}
                                </p>
                                <p className="text-xs text-slate-600">
                                    Solicitante: {term.requested_by_name ?? '—'} · Aprovador:{' '}
                                    {term.approved_by_name ?? '—'} · Motivo: {term.reason}
                                </p>
                                <p className="mt-1 text-xs text-slate-500">
                                    Documentos:{' '}
                                    {Array.isArray(term.items)
                                        ? term.items
                                              .map((i) => `#${i.document_id} (${i.sha256.slice(0, 12)}…)`)
                                              .join(', ')
                                        : ''}
                                </p>
                            </li>
                        ))}
                    </ul>
                )}
            </section>
        </ErpLayout>
    );
}
