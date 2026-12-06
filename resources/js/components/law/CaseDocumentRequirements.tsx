import { router, useForm } from '@inertiajs/react';
import { useState, type FormEvent } from 'react';
import { formatIsoDateBR, formatTimestampBR } from '../../i18n/cases';
import { documentValidationPtBR as t } from '../../i18n/documentValidation';

export interface ValidationResultView {
    id: number;
    vault_document_id: number;
    outcome: string;
    detected_kind: string;
    detected_kind_label: string;
    kind_matches: boolean | null;
    legibility: string;
    detected_issue_date: string | null;
    detected_expiry_date: string | null;
    age_days: number | null;
    within_max_age: boolean | null;
    holder_name_matches: string;
    completeness: string;
    confidence: string;
    issues: string[];
    summary: string | null;
    provider: string | null;
    model: string | null;
    request_id: string | null;
    created_at: string;
}

export interface DocumentRequirementView {
    id: number;
    label: string;
    expected_kind: string;
    expected_kind_label: string;
    max_age_days: number | null;
    status: string;
    manual_validation: boolean;
    contact_id: number;
    contact_name: string | null;
    vault_document_id: number | null;
    vault_document_title: string | null;
    reviewed_by_name: string | null;
    reviewed_at: string | null;
    review_notes: string | null;
    latest_result: ValidationResultView | null;
    history: ValidationResultView[];
}

export interface ExpectedKindOption {
    value: string;
    label: string;
}

export interface CaseContactOption {
    id: number;
    name: string;
}

export interface CaseVaultOption {
    id: number;
    title: string;
    mime_type: string;
}

interface Props {
    caseId: number;
    canValidate: boolean;
    aiEnabled: boolean;
    expectedKinds: ExpectedKindOption[];
    requirements: DocumentRequirementView[];
    contacts: CaseContactOption[];
    vaultDocuments: CaseVaultOption[];
}

function xsrfToken() {
    const cookie = document.cookie.split('; ').find((item) => item.startsWith('XSRF-TOKEN='));
    return cookie ? decodeURIComponent(cookie.slice('XSRF-TOKEN='.length)) : '';
}

const inputClass =
    'w-full rounded-lg border border-slate-300 bg-white px-3 py-1.5 text-sm text-slate-900 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-700';

const statusColors: Record<string, string> = {
    pendente: 'bg-slate-100 text-slate-700',
    recebido: 'bg-sky-100 text-sky-800',
    em_validacao: 'bg-indigo-100 text-indigo-800',
    validado: 'bg-emerald-100 text-emerald-800',
    requer_atencao: 'bg-amber-100 text-amber-900',
    recusado: 'bg-rose-100 text-rose-800',
};

function RequirementCard({
    caseId,
    req,
    canValidate,
    expectedKinds,
    contacts,
    vaultDocuments,
}: {
    caseId: number;
    req: DocumentRequirementView;
    canValidate: boolean;
    expectedKinds: ExpectedKindOption[];
    contacts: CaseContactOption[];
    vaultDocuments: CaseVaultOption[];
}) {
    const [editing, setEditing] = useState(false);
    const [showHistory, setShowHistory] = useState(false);
    const [notes, setNotes] = useState('');
    const [attachDocId, setAttachDocId] = useState('');

    const editForm = useForm({
        label: req.label,
        expected_kind: req.expected_kind,
        max_age_days: req.max_age_days ? String(req.max_age_days) : '',
        contact_id: String(req.contact_id),
    });

    const uploadForm = useForm({
        title: '',
        file: null as File | null,
    });

    const base = `/erp/juridico/processos/${caseId}/documentos-exigidos/${req.id}`;

    const handleEdit = (e: FormEvent) => {
        e.preventDefault();
        router.put(
            base,
            {
                label: editForm.data.label,
                expected_kind: editForm.data.expected_kind,
                max_age_days: editForm.data.max_age_days ? Number(editForm.data.max_age_days) : null,
                contact_id: Number(editForm.data.contact_id),
            },
            {
                preserveScroll: true,
                onSuccess: () => setEditing(false),
            },
        );
    };

    const handleUpload = (e: FormEvent) => {
        e.preventDefault();
        uploadForm.post(`${base}/upload`, {
            forceFormData: true,
            preserveScroll: true,
            headers: { 'X-XSRF-TOKEN': xsrfToken() },
            onSuccess: () => uploadForm.reset(),
        });
    };

    const handleAttach = (e: FormEvent) => {
        e.preventDefault();
        if (!attachDocId) return;
        router.post(
            `${base}/vincular`,
            { vault_document_id: Number(attachDocId) },
            { preserveScroll: true, onSuccess: () => setAttachDocId('') },
        );
    };

    const handleDecide = (status: 'validado' | 'recusado') => {
        router.post(
            `${base}/decisao`,
            { status, notes: notes.trim() || null },
            { preserveScroll: true, onSuccess: () => setNotes('') },
        );
    };

    const handleRemove = () => {
        if (window.confirm(t.removeConfirm(req.label))) {
            router.delete(base, { preserveScroll: true });
        }
    };

    const badgeClass = statusColors[req.status] ?? 'bg-slate-100 text-slate-700';

    return (
        <li className="rounded-lg border border-slate-200 p-4 space-y-3">
            <div className="flex flex-wrap items-start justify-between gap-2">
                <div>
                    <p className="font-medium text-slate-900">{req.label}</p>
                    <p className="text-xs text-slate-600">
                        {req.expected_kind_label}
                        {req.max_age_days ? ` · ${t.maxAgeLabel(req.max_age_days)}` : ''}
                        {req.contact_name ? ` · ${t.holderFieldLabel}: ${req.contact_name}` : ''}
                    </p>
                    {req.vault_document_title && (
                        <p className="mt-1 text-xs text-slate-700">
                            {t.linkedFileLabel}: <span className="font-medium">{req.vault_document_title}</span>
                        </p>
                    )}
                </div>
                <div className="flex flex-wrap items-center gap-2">
                    {req.manual_validation && (
                        <span className="rounded-full bg-slate-100 px-2.5 py-0.5 text-xs font-medium text-slate-700">
                            {t.manualBadge}
                        </span>
                    )}
                    <span className={`rounded-full px-2.5 py-0.5 text-xs font-semibold ${badgeClass}`}>
                        {t.statusLabels[req.status] ?? req.status}
                    </span>
                </div>
            </div>

            {req.reviewed_by_name && req.reviewed_at && (
                <p className="text-xs text-slate-600">
                    {t.reviewedBy(req.reviewed_by_name)} em {formatTimestampBR(req.reviewed_at)}
                    {req.review_notes ? ` — "${req.review_notes}"` : ''}
                </p>
            )}

            {req.latest_result && (
                <div className="rounded-md bg-slate-50 p-3 text-xs space-y-1.5 border border-slate-200">
                    <div className="flex flex-wrap items-center justify-between gap-2">
                        <span className="font-semibold text-slate-800">
                            {t.findingTitle}: {t.outcomeLabels[req.latest_result.outcome] ?? req.latest_result.outcome}
                        </span>
                        <span className="text-slate-500">{formatTimestampBR(req.latest_result.created_at)}</span>
                    </div>
                    {req.latest_result.summary && <p className="text-slate-700">{req.latest_result.summary}</p>}
                    <div className="flex flex-wrap gap-x-4 gap-y-1 text-slate-600">
                        <span>
                            {t.detectedKindLabel}: {req.latest_result.detected_kind_label}
                        </span>
                        <span>
                            {t.legibilityFieldLabel}:{' '}
                            {t.legibilityLabels[req.latest_result.legibility] ?? req.latest_result.legibility}
                        </span>
                        <span>
                            {t.holderLabels[req.latest_result.holder_name_matches] ??
                                req.latest_result.holder_name_matches}
                        </span>
                        <span>
                            {t.completenessFieldLabel}:{' '}
                            {t.completenessLabels[req.latest_result.completeness] ?? req.latest_result.completeness}
                        </span>
                        <span>
                            {t.confidenceFieldLabel}:{' '}
                            {t.confidenceLabels[req.latest_result.confidence] ?? req.latest_result.confidence}
                        </span>
                        {req.latest_result.detected_issue_date && (
                            <span>
                                {t.issueDateFieldLabel}: {formatIsoDateBR(req.latest_result.detected_issue_date)}
                            </span>
                        )}
                        {req.latest_result.age_days !== null && (
                            <span>
                                {t.ageFieldLabel}: {t.ageLabel(req.latest_result.age_days)}
                            </span>
                        )}
                    </div>
                    {req.latest_result.issues.length > 0 && (
                        <ul className="list-disc pl-5 text-amber-900 space-y-0.5">
                            {req.latest_result.issues.map((issue, idx) => (
                                <li key={idx}>{issue}</li>
                            ))}
                        </ul>
                    )}
                </div>
            )}

            {req.history.length > 0 && (
                <div>
                    <button
                        type="button"
                        onClick={() => setShowHistory((v) => !v)}
                        className="text-xs font-medium text-indigo-700 hover:underline"
                    >
                        {t.historyTitle} ({req.history.length})
                    </button>
                    {showHistory && (
                        <ul className="mt-2 space-y-1.5 border-l-2 border-slate-200 pl-3 text-xs text-slate-600">
                            {req.history.map((item) => (
                                <li key={item.id}>
                                    <span className="font-medium">{t.outcomeLabels[item.outcome] ?? item.outcome}</span>{' '}
                                    · {item.detected_kind_label} · {formatTimestampBR(item.created_at)}
                                    {item.issues.length > 0 ? ` — ${item.issues.join('; ')}` : ''}
                                </li>
                            ))}
                        </ul>
                    )}
                </div>
            )}

            {canValidate && editing && (
                <form onSubmit={handleEdit} className="grid gap-3 border-t border-slate-200 pt-3 sm:grid-cols-2">
                    <div className="sm:col-span-2">
                        <label className="block text-xs font-medium text-slate-700 mb-1">{t.labelField}</label>
                        <input
                            type="text"
                            required
                            className={inputClass}
                            value={editForm.data.label}
                            onChange={(e) => editForm.setData('label', e.target.value)}
                        />
                    </div>
                    <div>
                        <label className="block text-xs font-medium text-slate-700 mb-1">{t.kindField}</label>
                        <select
                            className={inputClass}
                            value={editForm.data.expected_kind}
                            onChange={(e) => editForm.setData('expected_kind', e.target.value)}
                        >
                            {expectedKinds.map((opt) => (
                                <option key={opt.value} value={opt.value}>
                                    {opt.label}
                                </option>
                            ))}
                        </select>
                    </div>
                    <div>
                        <label className="block text-xs font-medium text-slate-700 mb-1">{t.maxAgeField}</label>
                        <input
                            type="number"
                            min={1}
                            className={inputClass}
                            value={editForm.data.max_age_days}
                            onChange={(e) => editForm.setData('max_age_days', e.target.value)}
                        />
                    </div>
                    <div className="sm:col-span-2">
                        <label className="block text-xs font-medium text-slate-700 mb-1">{t.contactField}</label>
                        <select
                            className={inputClass}
                            value={editForm.data.contact_id}
                            onChange={(e) => editForm.setData('contact_id', e.target.value)}
                        >
                            {contacts.map((c) => (
                                <option key={c.id} value={c.id}>
                                    {c.name}
                                </option>
                            ))}
                        </select>
                    </div>
                    <div className="sm:col-span-2 flex gap-2">
                        <button
                            type="submit"
                            className="rounded-lg bg-indigo-700 px-3 py-1.5 text-xs font-semibold text-white hover:bg-indigo-800"
                        >
                            {t.saveButton}
                        </button>
                        <button
                            type="button"
                            onClick={() => setEditing(false)}
                            className="rounded-lg border border-slate-300 px-3 py-1.5 text-xs font-medium text-slate-700"
                        >
                            {t.cancelButton}
                        </button>
                    </div>
                </form>
            )}

            {canValidate && (
                <div className="border-t border-slate-200 pt-3 space-y-3">
                    <div className="grid gap-3 sm:grid-cols-2">
                        <form onSubmit={handleUpload} className="space-y-2">
                            <label className="block text-xs font-medium text-slate-700">{t.uploadLabel}</label>
                            <input
                                type="text"
                                placeholder={t.uploadTitlePlaceholder}
                                className={inputClass}
                                value={uploadForm.data.title}
                                onChange={(e) => uploadForm.setData('title', e.target.value)}
                            />
                            <div className="flex flex-wrap items-center gap-2">
                                <input
                                    type="file"
                                    accept=".pdf,.jpg,.jpeg,.png"
                                    onChange={(e) => uploadForm.setData('file', e.target.files?.[0] ?? null)}
                                    className="text-xs text-slate-700"
                                />
                                <button
                                    type="submit"
                                    disabled={!uploadForm.data.file || uploadForm.processing}
                                    className="rounded-lg bg-indigo-700 px-3 py-1.5 text-xs font-semibold text-white hover:bg-indigo-800 disabled:opacity-50"
                                >
                                    {t.uploadButton}
                                </button>
                            </div>
                        </form>

                        {vaultDocuments.length > 0 && (
                            <form onSubmit={handleAttach} className="space-y-2">
                                <label className="block text-xs font-medium text-slate-700">{t.attachLabel}</label>
                                <div className="flex gap-2">
                                    <select
                                        className={inputClass}
                                        value={attachDocId}
                                        onChange={(e) => setAttachDocId(e.target.value)}
                                    >
                                        <option value="">{t.attachPlaceholder}</option>
                                        {vaultDocuments.map((doc) => (
                                            <option key={doc.id} value={doc.id}>
                                                {doc.title}
                                            </option>
                                        ))}
                                    </select>
                                    <button
                                        type="submit"
                                        disabled={!attachDocId}
                                        className="shrink-0 rounded-lg border border-slate-300 bg-white px-3 py-1.5 text-xs font-semibold text-slate-800 hover:bg-slate-50 disabled:opacity-50"
                                    >
                                        {t.attachButton}
                                    </button>
                                </div>
                            </form>
                        )}
                    </div>

                    <div className="flex flex-wrap items-center gap-2">
                        <input
                            type="text"
                            placeholder={t.notesPlaceholder}
                            className="min-w-48 flex-1 rounded-lg border border-slate-300 bg-white px-3 py-1.5 text-xs text-slate-900"
                            value={notes}
                            onChange={(e) => setNotes(e.target.value)}
                        />
                        <button
                            type="button"
                            onClick={() => handleDecide('validado')}
                            className="rounded-lg bg-emerald-700 px-3 py-1.5 text-xs font-semibold text-white hover:bg-emerald-800"
                        >
                            {t.confirmButton}
                        </button>
                        <button
                            type="button"
                            onClick={() => handleDecide('recusado')}
                            className="rounded-lg bg-rose-700 px-3 py-1.5 text-xs font-semibold text-white hover:bg-rose-800"
                        >
                            {t.refuseButton}
                        </button>
                        {req.vault_document_id && (
                            <button
                                type="button"
                                onClick={() => router.post(`${base}/validar`, {}, { preserveScroll: true })}
                                className="rounded-lg border border-slate-300 px-3 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-50"
                            >
                                {t.revalidateButton}
                            </button>
                        )}
                        <button
                            type="button"
                            onClick={() => setEditing((v) => !v)}
                            className="rounded-lg border border-slate-300 px-3 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-50"
                        >
                            {t.editButton}
                        </button>
                        <button
                            type="button"
                            onClick={handleRemove}
                            className="rounded-lg border border-rose-200 px-3 py-1.5 text-xs font-medium text-rose-700 hover:bg-rose-50"
                        >
                            {t.removeButton}
                        </button>
                    </div>
                </div>
            )}
        </li>
    );
}

export default function CaseDocumentRequirements({
    caseId,
    canValidate,
    aiEnabled,
    expectedKinds,
    requirements,
    contacts,
    vaultDocuments,
}: Props) {
    const addForm = useForm({
        label: '',
        expected_kind: expectedKinds[0]?.value ?? 'rg_cnh',
        max_age_days: '',
        contact_id: contacts[0] ? String(contacts[0].id) : '',
    });

    const handleAdd = (e: FormEvent) => {
        e.preventDefault();
        router.post(
            `/erp/juridico/processos/${caseId}/documentos-exigidos`,
            {
                label: addForm.data.label,
                expected_kind: addForm.data.expected_kind,
                max_age_days: addForm.data.max_age_days ? Number(addForm.data.max_age_days) : null,
                contact_id: Number(addForm.data.contact_id),
            },
            {
                preserveScroll: true,
                onSuccess: () => addForm.setData('label', ''),
            },
        );
    };

    return (
        <section
            aria-labelledby="case-document-requirements"
            className="rounded-xl border border-slate-200 bg-white p-6 space-y-4"
        >
            <h2 id="case-document-requirements" className="text-base font-semibold text-slate-900">
                {t.sectionTitle}
            </h2>

            {!aiEnabled && (
                <p className="rounded-lg border border-amber-200 bg-amber-50 px-3 py-2 text-xs text-amber-900">
                    {t.aiDisabledNotice}
                </p>
            )}

            {requirements.length === 0 ? (
                <p className="text-sm text-slate-600">{t.empty}</p>
            ) : (
                <ul className="space-y-3">
                    {requirements.map((req) => (
                        <RequirementCard
                            key={req.id}
                            caseId={caseId}
                            req={req}
                            canValidate={canValidate}
                            expectedKinds={expectedKinds}
                            contacts={contacts}
                            vaultDocuments={vaultDocuments}
                        />
                    ))}
                </ul>
            )}

            {canValidate && contacts.length > 0 && (
                <form onSubmit={handleAdd} className="border-t border-slate-200 pt-4 space-y-3">
                    <h3 className="text-sm font-semibold text-slate-800">{t.addTitle}</h3>
                    <div className="grid gap-3 sm:grid-cols-2">
                        <div className="sm:col-span-2">
                            <label htmlFor="doc-req-label" className="block text-xs font-medium text-slate-700 mb-1">
                                {t.labelField}
                            </label>
                            <input
                                id="doc-req-label"
                                type="text"
                                required
                                placeholder={t.labelPlaceholder}
                                className={inputClass}
                                value={addForm.data.label}
                                onChange={(e) => addForm.setData('label', e.target.value)}
                            />
                        </div>
                        <div>
                            <label htmlFor="doc-req-kind" className="block text-xs font-medium text-slate-700 mb-1">
                                {t.kindField}
                            </label>
                            <select
                                id="doc-req-kind"
                                className={inputClass}
                                value={addForm.data.expected_kind}
                                onChange={(e) => addForm.setData('expected_kind', e.target.value)}
                            >
                                {expectedKinds.map((opt) => (
                                    <option key={opt.value} value={opt.value}>
                                        {opt.label}
                                    </option>
                                ))}
                            </select>
                        </div>
                        <div>
                            <label htmlFor="doc-req-age" className="block text-xs font-medium text-slate-700 mb-1">
                                {t.maxAgeField}
                            </label>
                            <input
                                id="doc-req-age"
                                type="number"
                                min={1}
                                placeholder={t.maxAgePlaceholder}
                                className={inputClass}
                                value={addForm.data.max_age_days}
                                onChange={(e) => addForm.setData('max_age_days', e.target.value)}
                            />
                        </div>
                        <div className="sm:col-span-2">
                            <label htmlFor="doc-req-contact" className="block text-xs font-medium text-slate-700 mb-1">
                                {t.contactField}
                            </label>
                            <select
                                id="doc-req-contact"
                                className={inputClass}
                                value={addForm.data.contact_id}
                                onChange={(e) => addForm.setData('contact_id', e.target.value)}
                            >
                                {contacts.map((c) => (
                                    <option key={c.id} value={c.id}>
                                        {c.name}
                                    </option>
                                ))}
                            </select>
                        </div>
                    </div>
                    <button
                        type="submit"
                        disabled={addForm.processing}
                        className="rounded-lg bg-indigo-700 px-4 py-2 text-xs font-semibold text-white hover:bg-indigo-800"
                    >
                        {t.addButton}
                    </button>
                </form>
            )}
        </section>
    );
}
