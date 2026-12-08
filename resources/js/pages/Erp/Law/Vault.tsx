import { Head, Link, router, useForm, usePage } from '@inertiajs/react';
import { useState, type ChangeEvent, type FormEvent } from 'react';
import ErpLayout from '../../../layouts/ErpLayout';
import { formatTimestampBR } from '../../../i18n/cases';
import { formatVaultSizeBR, vaultPtBR as t } from '../../../i18n/vault';

interface VersionRow {
    id: number;
    version_number: number;
    mime_type: string;
    size_bytes: number;
    sha256: string;
    uploaded_by: string | null;
    change_note: string | null;
    restored_from_version_id: number | null;
    created_at: string;
}

interface LifecycleLogRow {
    id: number;
    from_state: string | null;
    to_state: string;
    actor: string | null;
    reason: string | null;
    outside_platform_signed: boolean;
    created_at: string;
}

interface DocumentRow {
    id: number;
    title: string;
    kind: string | null;
    confidentiality_level: string;
    lifecycle_state: string;
    requires_review: boolean;
    current_version_number: number;
    revision: number;
    allowed_transitions: string[];
    document_origin: string;
    digitized_at: string | null;
    digitized_by_name: string | null;
    digitization_document_type: string | null;
    digitization_process: string | null;
    last_integrity_check_at: string | null;
    last_integrity_status: string | null;
    retention_ends_on: string | null;
    legal_hold: boolean;
    legal_hold_reason: string | null;
    case_id: number | null;
    case_label: string | null;
    contact_id: number | null;
    contact_name: string | null;
    uploaded_by: string | null;
    size_bytes: number | null;
    mime_type: string | null;
    sha256: string | null;
    created_at: string | null;
    can_delete: boolean;
    versions: VersionRow[];
    lifecycle_logs: LifecycleLogRow[];
}

interface Props {
    firm: { id: number; name: string };
    documents: DocumentRow[];
    cases: { id: number; label: string }[];
    contacts: { id: number; name: string }[];
    kinds: string[];
    lifecycle_states: string[];
    selected_lifecycle_state: string | null;
    can_manage: boolean;
    can_manage_lifecycle: boolean;
    can_dispose: boolean;
}

const inputClass =
    'w-full rounded-lg border border-slate-300 bg-white px-3 py-2 text-sm text-slate-900 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-700';
const buttonClass =
    'rounded-lg bg-indigo-700 px-4 py-2 text-sm font-semibold text-white hover:bg-indigo-800 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-700 disabled:cursor-not-allowed disabled:opacity-60';

function xsrfToken() {
    const cookie = document.cookie.split('; ').find((item) => item.startsWith('XSRF-TOKEN='));
    return cookie ? decodeURIComponent(cookie.slice('XSRF-TOKEN='.length)) : '';
}

function formatDateBR(isoDate: string): string {
    const parts = isoDate.split('-');
    if (parts.length !== 3) return isoDate;
    return `${parts[2]}/${parts[1]}/${parts[0]}`;
}

export default function Vault({
    firm,
    documents,
    cases,
    contacts,
    kinds,
    lifecycle_states,
    selected_lifecycle_state,
    can_manage,
    can_manage_lifecycle,
    can_dispose,
}: Props) {
    const { status, errors: pageErrors } = usePage<{ status?: string; errors?: Record<string, string> }>().props;
    const form = useForm({
        title: '',
        kind: 'other',
        legal_case_id: '',
        contact_id: '',
        lifecycle_state: 'arquivado',
        requires_review: false,
        document_origin: 'nato_digital',
        digitized_at: '',
        digitized_by_name: '',
        digitization_document_type: '',
        digitization_process: '',
        file: null as File | null,
    });
    const [transitionReasons, setTransitionReasons] = useState<Record<number, string>>({});
    const [versionFiles, setVersionFiles] = useState<Record<number, File | null>>({});
    const [versionNotes, setVersionNotes] = useState<Record<number, string>>({});

    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post('/erp/juridico/documentos', {
            forceFormData: true,
            headers: { 'X-XSRF-TOKEN': xsrfToken() },
            onSuccess: () => form.reset(),
        });
    };

    const update =
        (key: 'kind' | 'legal_case_id' | 'contact_id' | 'lifecycle_state' | 'document_origin') =>
        (event: ChangeEvent<HTMLSelectElement>) =>
            form.setData(key, event.target.value);

    const remove = (document: DocumentRow) => {
        if (window.confirm(t.removeConfirmation(document.title))) {
            router.delete(`/erp/juridico/documentos/${document.id}`);
        }
    };

    const filterByLifecycle = (value: string) => {
        router.get('/erp/juridico/documentos', value ? { lifecycle_state: value } : {}, {
            preserveState: true,
            replace: true,
        });
    };

    const transition = (doc: DocumentRow, toState: string) => {
        const reason = transitionReasons[doc.id] ?? '';
        router.post(`/erp/juridico/documentos/${doc.id}/ciclo`, {
            to_state: toState,
            expected_revision: doc.revision,
            reason: reason || null,
            outside_platform_signed: toState === 'assinado',
        });
    };

    const uploadVersion = (doc: DocumentRow, event: FormEvent) => {
        event.preventDefault();
        const file = versionFiles[doc.id];
        if (!file) return;
        const data = new FormData();
        data.append('file', file);
        data.append('expected_revision', String(doc.revision));
        if (versionNotes[doc.id]) {
            data.append('change_note', versionNotes[doc.id]);
        }
        router.post(`/erp/juridico/documentos/${doc.id}/versoes`, data, {
            forceFormData: true,
            headers: { 'X-XSRF-TOKEN': xsrfToken() },
        });
    };

    const toggleHold = (doc: DocumentRow) => {
        if (doc.legal_hold) {
            router.post(`/erp/juridico/documentos/${doc.id}/bloqueio-legal`, {
                hold: false,
                expected_revision: doc.revision,
            });
            return;
        }
        const reason = window.prompt(t.legalHoldReasonPrompt);
        if (!reason?.trim()) return;
        router.post(`/erp/juridico/documentos/${doc.id}/bloqueio-legal`, {
            hold: true,
            expected_revision: doc.revision,
            reason: reason.trim(),
        });
    };

    return (
        <ErpLayout firmName={firm.name} title={t.pageTitle}>
            <Head title={`${t.pageTitle} — ActaZ`} />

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

            <div className="mb-6 flex flex-wrap items-center justify-between gap-4">
                <p className="max-w-3xl text-sm leading-6 text-slate-600">{t.pageDescription}</p>
                {can_dispose && (
                    <Link
                        href="/adm/eliminacao-documentos"
                        className="rounded-lg border border-slate-300 bg-white px-3 py-2 text-sm font-medium text-slate-800 hover:bg-slate-50"
                    >
                        {t.disposalLink}
                    </Link>
                )}
            </div>

            {can_manage && (
                <form
                    onSubmit={submit}
                    className="mb-8 grid gap-4 rounded-xl border border-slate-200 bg-white p-5 shadow-sm md:grid-cols-2"
                >
                    <div className="md:col-span-2">
                        <h2 className="text-base font-semibold text-slate-900">{t.addDocument}</h2>
                    </div>
                    <div>
                        <label htmlFor="vault-title" className="mb-1 block text-sm font-medium text-slate-700">
                            {t.title}
                        </label>
                        <input
                            id="vault-title"
                            value={form.data.title}
                            onChange={(event) => form.setData('title', event.target.value)}
                            maxLength={255}
                            required
                            className={inputClass}
                        />
                        {form.errors.title && <p className="mt-1 text-sm text-red-700">{form.errors.title}</p>}
                    </div>
                    <div>
                        <label htmlFor="vault-kind" className="mb-1 block text-sm font-medium text-slate-700">
                            {t.kind}
                        </label>
                        <select id="vault-kind" value={form.data.kind} onChange={update('kind')} className={inputClass}>
                            {kinds.map((kind) => (
                                <option key={kind} value={kind}>
                                    {t.kindLabels[kind] ?? kind}
                                </option>
                            ))}
                        </select>
                        {form.errors.kind && <p className="mt-1 text-sm text-red-700">{form.errors.kind}</p>}
                    </div>
                    <div>
                        <label htmlFor="vault-case" className="mb-1 block text-sm font-medium text-slate-700">
                            {t.linkedCase}
                        </label>
                        <select
                            id="vault-case"
                            value={form.data.legal_case_id}
                            onChange={update('legal_case_id')}
                            className={inputClass}
                        >
                            <option value="">{t.noLink}</option>
                            {cases.map((legalCase) => (
                                <option key={legalCase.id} value={legalCase.id}>
                                    {legalCase.label}
                                </option>
                            ))}
                        </select>
                        {form.errors.legal_case_id && (
                            <p className="mt-1 text-sm text-red-700">{form.errors.legal_case_id}</p>
                        )}
                    </div>
                    <div>
                        <label htmlFor="vault-contact" className="mb-1 block text-sm font-medium text-slate-700">
                            {t.linkedContact}
                        </label>
                        <select
                            id="vault-contact"
                            value={form.data.contact_id}
                            onChange={update('contact_id')}
                            className={inputClass}
                        >
                            <option value="">{t.noLink}</option>
                            {contacts.map((contact) => (
                                <option key={contact.id} value={contact.id}>
                                    {contact.name}
                                </option>
                            ))}
                        </select>
                        {form.errors.contact_id && (
                            <p className="mt-1 text-sm text-red-700">{form.errors.contact_id}</p>
                        )}
                    </div>
                    <div>
                        <label htmlFor="vault-lifecycle" className="mb-1 block text-sm font-medium text-slate-700">
                            {t.initialLifecycle}
                        </label>
                        <select
                            id="vault-lifecycle"
                            value={form.data.lifecycle_state}
                            onChange={update('lifecycle_state')}
                            className={inputClass}
                        >
                            <option value="arquivado">{t.lifecycleLabels.arquivado}</option>
                            <option value="rascunho">{t.lifecycleLabels.rascunho}</option>
                            <option value="solicitado">{t.lifecycleLabels.solicitado}</option>
                        </select>
                    </div>
                    <div>
                        <label htmlFor="vault-origin" className="mb-1 block text-sm font-medium text-slate-700">
                            {t.originLabel}
                        </label>
                        <select
                            id="vault-origin"
                            value={form.data.document_origin}
                            onChange={update('document_origin')}
                            className={inputClass}
                        >
                            <option value="nato_digital">{t.originLabels.nato_digital}</option>
                            <option value="digitalizado">{t.originLabels.digitalizado}</option>
                        </select>
                    </div>

                    {form.data.document_origin === 'digitalizado' && (
                        <>
                            <div>
                                <label
                                    htmlFor="vault-digitized-at"
                                    className="mb-1 block text-sm font-medium text-slate-700"
                                >
                                    {t.digitizedAt}
                                </label>
                                <input
                                    id="vault-digitized-at"
                                    type="date"
                                    required
                                    value={form.data.digitized_at}
                                    onChange={(e) => form.setData('digitized_at', e.target.value)}
                                    className={inputClass}
                                />
                            </div>
                            <div>
                                <label
                                    htmlFor="vault-digitized-by"
                                    className="mb-1 block text-sm font-medium text-slate-700"
                                >
                                    {t.digitizedByName}
                                </label>
                                <input
                                    id="vault-digitized-by"
                                    required
                                    value={form.data.digitized_by_name}
                                    onChange={(e) => form.setData('digitized_by_name', e.target.value)}
                                    className={inputClass}
                                />
                            </div>
                            <div>
                                <label
                                    htmlFor="vault-digitization-type"
                                    className="mb-1 block text-sm font-medium text-slate-700"
                                >
                                    {t.digitizationDocumentType}
                                </label>
                                <input
                                    id="vault-digitization-type"
                                    required
                                    value={form.data.digitization_document_type}
                                    onChange={(e) => form.setData('digitization_document_type', e.target.value)}
                                    className={inputClass}
                                />
                            </div>
                            <div>
                                <label
                                    htmlFor="vault-digitization-process"
                                    className="mb-1 block text-sm font-medium text-slate-700"
                                >
                                    {t.digitizationProcess}
                                </label>
                                <input
                                    id="vault-digitization-process"
                                    required
                                    value={form.data.digitization_process}
                                    onChange={(e) => form.setData('digitization_process', e.target.value)}
                                    className={inputClass}
                                />
                            </div>
                        </>
                    )}

                    <div className="md:col-span-2 flex items-center gap-2">
                        <input
                            id="vault-requires-review"
                            type="checkbox"
                            checked={form.data.requires_review}
                            onChange={(e) => form.setData('requires_review', e.target.checked)}
                            className="h-4 w-4 rounded border-slate-300 text-indigo-700"
                        />
                        <label htmlFor="vault-requires-review" className="text-sm text-slate-700">
                            {t.requiresReview}
                        </label>
                    </div>

                    <div className="md:col-span-2">
                        <label htmlFor="vault-file" className="mb-1 block text-sm font-medium text-slate-700">
                            {t.file}
                        </label>
                        <input
                            id="vault-file"
                            type="file"
                            accept="application/pdf,image/jpeg,image/png"
                            required
                            onChange={(event) => form.setData('file', event.currentTarget.files?.[0] ?? null)}
                            className={inputClass}
                        />
                        <p className="mt-1 text-xs text-slate-500">{t.acceptedFiles}</p>
                        {form.errors.file && <p className="mt-1 text-sm text-red-700">{form.errors.file}</p>}
                    </div>
                    <div className="md:col-span-2">
                        <button type="submit" disabled={form.processing} className={buttonClass}>
                            {form.processing ? t.uploading : t.upload}
                        </button>
                    </div>
                </form>
            )}

            <section
                aria-labelledby="vault-list-title"
                className="overflow-hidden rounded-xl border border-slate-200 bg-white shadow-sm"
            >
                <div className="flex flex-wrap items-center justify-between gap-3 border-b border-slate-200 px-5 py-4">
                    <h2 id="vault-list-title" className="font-semibold text-slate-900">
                        {t.storedDocuments}
                    </h2>
                    <div className="flex items-center gap-2">
                        <label htmlFor="vault-filter-lifecycle" className="text-sm text-slate-700">
                            {t.filterByLifecycle}
                        </label>
                        <select
                            id="vault-filter-lifecycle"
                            value={selected_lifecycle_state ?? ''}
                            onChange={(e) => filterByLifecycle(e.target.value)}
                            className="rounded-lg border border-slate-300 bg-white px-2.5 py-1.5 text-sm text-slate-900"
                        >
                            <option value="">{t.allStates}</option>
                            {lifecycle_states.map((st) => (
                                <option key={st} value={st}>
                                    {t.lifecycleLabels[st] ?? st}
                                </option>
                            ))}
                        </select>
                    </div>
                </div>
                {documents.length === 0 ? (
                    <p className="px-5 py-8 text-sm text-slate-600">{t.empty}</p>
                ) : (
                    <ul className="divide-y divide-slate-200">
                        {documents.map((document) => (
                            <li key={document.id} className="space-y-3 px-5 py-5">
                                <div className="flex flex-col gap-4 sm:flex-row sm:items-start sm:justify-between">
                                    <div className="min-w-0">
                                        <div className="flex flex-wrap items-center gap-2">
                                            <h3 className="truncate font-medium text-slate-900">{document.title}</h3>
                                            <span className="rounded-full bg-indigo-50 px-2.5 py-0.5 text-xs font-medium text-indigo-800">
                                                {t.lifecycleLabels[document.lifecycle_state] ??
                                                    document.lifecycle_state}
                                            </span>
                                            <span className="rounded-full bg-slate-100 px-2 py-0.5 text-xs font-medium text-slate-700">
                                                v{document.current_version_number}
                                            </span>
                                            {document.legal_hold && (
                                                <span className="rounded-full bg-amber-100 px-2.5 py-0.5 text-xs font-medium text-amber-900">
                                                    {t.legalHoldActive}
                                                </span>
                                            )}
                                            {document.last_integrity_status === 'ok' && (
                                                <span className="rounded-full bg-emerald-100 px-2 py-0.5 text-xs font-medium text-emerald-800">
                                                    {t.integrityOk}
                                                </span>
                                            )}
                                            {document.last_integrity_status === 'corrupted' && (
                                                <span className="rounded-full bg-red-100 px-2 py-0.5 text-xs font-medium text-red-800">
                                                    {t.integrityCorrupted}
                                                </span>
                                            )}
                                        </div>
                                        {document.kind && document.size_bytes !== null && document.created_at && (
                                            <>
                                                <p className="mt-1 text-sm text-slate-600">
                                                    {t.kindLabels[document.kind] ?? t.genericDocument} ·{' '}
                                                    {formatVaultSizeBR(document.size_bytes)} ·{' '}
                                                    {formatTimestampBR(document.created_at)}
                                                    {document.retention_ends_on
                                                        ? ` · ${t.retentionEndsOn(formatDateBR(document.retention_ends_on))}`
                                                        : ''}
                                                </p>
                                                <p className="mt-1 truncate text-xs text-slate-500">
                                                    {document.case_label ?? document.contact_name ?? t.noLinkedRecord}
                                                    {document.uploaded_by ? ` · ${t.sentBy(document.uploaded_by)}` : ''}
                                                </p>
                                            </>
                                        )}
                                        {document.document_origin === 'digitalizado' && (
                                            <p className="mt-1 text-xs text-slate-600">
                                                Decreto 10.278/2020: {document.digitization_document_type} ·{' '}
                                                {document.digitized_at ? formatDateBR(document.digitized_at) : ''} ·{' '}
                                                {document.digitized_by_name} · {document.digitization_process}
                                            </p>
                                        )}
                                        {document.sha256 && (
                                            <p className="mt-1 break-all text-xs text-slate-400">
                                                {t.sha256(document.sha256)}
                                            </p>
                                        )}
                                    </div>
                                    <div className="flex shrink-0 flex-wrap items-center gap-3">
                                        <a
                                            href={`/erp/juridico/documentos/arquivos/${document.id}`}
                                            className="text-sm font-semibold text-indigo-700 underline hover:text-indigo-900"
                                        >
                                            {t.download}
                                        </a>
                                        <button
                                            type="button"
                                            onClick={() =>
                                                router.post(
                                                    `/erp/juridico/documentos/${document.id}/verificar-integridade`,
                                                )
                                            }
                                            className="rounded-md border border-slate-300 px-2.5 py-1 text-xs font-medium text-slate-700 hover:bg-slate-50"
                                        >
                                            {t.verifyIntegrity}
                                        </button>
                                        {can_manage_lifecycle && (
                                            <button
                                                type="button"
                                                onClick={() => toggleHold(document)}
                                                className="rounded-md border border-amber-300 px-2.5 py-1 text-xs font-medium text-amber-900 hover:bg-amber-50"
                                            >
                                                {document.legal_hold ? t.toggleLegalHoldOff : t.toggleLegalHoldOn}
                                            </button>
                                        )}
                                        {can_manage && document.can_delete && (
                                            <button
                                                type="button"
                                                onClick={() => remove(document)}
                                                className="rounded-md px-2 py-1 text-sm font-medium text-red-700 hover:bg-red-50 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-red-700"
                                            >
                                                {t.remove}
                                            </button>
                                        )}
                                    </div>
                                </div>

                                {can_manage_lifecycle && document.allowed_transitions.length > 0 && (
                                    <div className="flex flex-wrap items-center gap-2 rounded-lg bg-slate-50 p-3">
                                        <input
                                            type="text"
                                            placeholder={t.transitionReasonPlaceholder}
                                            value={transitionReasons[document.id] ?? ''}
                                            onChange={(e) =>
                                                setTransitionReasons((prev) => ({
                                                    ...prev,
                                                    [document.id]: e.target.value,
                                                }))
                                            }
                                            className="min-w-[220px] flex-1 rounded-md border border-slate-300 bg-white px-2.5 py-1 text-xs text-slate-900"
                                        />
                                        {document.allowed_transitions.map((nextState) => (
                                            <button
                                                key={nextState}
                                                type="button"
                                                onClick={() => transition(document, nextState)}
                                                className="rounded-md bg-slate-800 px-2.5 py-1 text-xs font-medium text-white hover:bg-slate-900"
                                            >
                                                {t.transitionTo}: {t.lifecycleLabels[nextState] ?? nextState}
                                            </button>
                                        ))}
                                    </div>
                                )}

                                {can_manage &&
                                    document.lifecycle_state !== 'retencao' &&
                                    document.lifecycle_state !== 'descartado' && (
                                        <form
                                            onSubmit={(e) => uploadVersion(document, e)}
                                            className="flex flex-wrap items-center gap-2 text-xs"
                                        >
                                            <input
                                                type="file"
                                                accept="application/pdf,image/jpeg,image/png"
                                                onChange={(e) =>
                                                    setVersionFiles((prev) => ({
                                                        ...prev,
                                                        [document.id]: e.currentTarget.files?.[0] ?? null,
                                                    }))
                                                }
                                                className="text-xs text-slate-700"
                                            />
                                            <input
                                                type="text"
                                                placeholder={t.changeNotePlaceholder}
                                                value={versionNotes[document.id] ?? ''}
                                                onChange={(e) =>
                                                    setVersionNotes((prev) => ({
                                                        ...prev,
                                                        [document.id]: e.target.value,
                                                    }))
                                                }
                                                className="rounded-md border border-slate-300 px-2 py-1 text-xs text-slate-900"
                                            />
                                            <button
                                                type="submit"
                                                className="rounded-md border border-indigo-300 bg-indigo-50 px-2.5 py-1 font-medium text-indigo-800 hover:bg-indigo-100"
                                            >
                                                {t.uploadNewVersion}
                                            </button>
                                        </form>
                                    )}

                                {document.versions.length > 0 && (
                                    <details className="text-xs text-slate-600">
                                        <summary className="cursor-pointer font-medium text-slate-700">
                                            {t.versionsTitle} ({document.versions.length})
                                        </summary>
                                        <ul className="mt-2 space-y-1 pl-4">
                                            {document.versions.map((ver) => (
                                                <li key={ver.id} className="flex flex-wrap items-center gap-2">
                                                    <span className="font-semibold">v{ver.version_number}</span>
                                                    <span>{formatVaultSizeBR(ver.size_bytes)}</span>
                                                    <span>{ver.sha256.slice(0, 12)}…</span>
                                                    {ver.change_note && <span>— {ver.change_note}</span>}
                                                    <a
                                                        href={`/erp/juridico/documentos/${document.id}/versoes/${ver.id}`}
                                                        className="text-indigo-700 underline"
                                                    >
                                                        {t.downloadVersion}
                                                    </a>
                                                    {can_manage &&
                                                        ver.version_number !== document.current_version_number && (
                                                            <button
                                                                type="button"
                                                                onClick={() =>
                                                                    router.post(
                                                                        `/erp/juridico/documentos/${document.id}/versoes/${ver.id}/restaurar`,
                                                                        { expected_revision: document.revision },
                                                                    )
                                                                }
                                                                className="text-indigo-700 underline"
                                                            >
                                                                {t.restoreVersion}
                                                            </button>
                                                        )}
                                                </li>
                                            ))}
                                        </ul>
                                    </details>
                                )}
                            </li>
                        ))}
                    </ul>
                )}
            </section>
        </ErpLayout>
    );
}
