import { Head, router, useForm, usePage } from '@inertiajs/react';
import type { ChangeEvent, FormEvent } from 'react';
import ErpLayout from '../../../layouts/ErpLayout';
import { formatTimestampBR } from '../../../i18n/cases';
import { formatVaultSizeBR, vaultPtBR as t } from '../../../i18n/vault';

interface DocumentRow {
    id: number;
    title: string;
    kind: string | null;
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
}

interface Props {
    firm: { id: number; name: string };
    documents: DocumentRow[];
    cases: { id: number; label: string }[];
    contacts: { id: number; name: string }[];
    kinds: string[];
    can_manage: boolean;
}

const inputClass =
    'w-full rounded-lg border border-slate-300 bg-white px-3 py-2 text-sm text-slate-900 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-700';
const buttonClass =
    'rounded-lg bg-indigo-700 px-4 py-2 text-sm font-semibold text-white hover:bg-indigo-800 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-indigo-700 disabled:cursor-not-allowed disabled:opacity-60';

function xsrfToken() {
    const cookie = document.cookie.split('; ').find((item) => item.startsWith('XSRF-TOKEN='));
    return cookie ? decodeURIComponent(cookie.slice('XSRF-TOKEN='.length)) : '';
}

export default function Vault({ firm, documents, cases, contacts, kinds, can_manage }: Props) {
    const { status } = usePage<{ status?: string }>().props;
    const form = useForm({ title: '', kind: 'other', legal_case_id: '', contact_id: '', file: null as File | null });

    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post('/erp/juridico/documentos', {
            forceFormData: true,
            headers: { 'X-XSRF-TOKEN': xsrfToken() },
            onSuccess: () => form.reset(),
        });
    };

    const update = (key: 'kind' | 'legal_case_id' | 'contact_id') => (event: ChangeEvent<HTMLSelectElement>) =>
        form.setData(key, event.target.value);

    const remove = (document: DocumentRow) => {
        if (window.confirm(t.removeConfirmation(document.title))) {
            router.delete(`/erp/juridico/documentos/${document.id}`);
        }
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

            <div className="mb-6">
                <p className="max-w-3xl text-sm leading-6 text-slate-600">{t.pageDescription}</p>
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
                <div className="border-b border-slate-200 px-5 py-4">
                    <h2 id="vault-list-title" className="font-semibold text-slate-900">
                        {t.storedDocuments}
                    </h2>
                </div>
                {documents.length === 0 ? (
                    <p className="px-5 py-8 text-sm text-slate-600">{t.empty}</p>
                ) : (
                    <ul className="divide-y divide-slate-200">
                        {documents.map((document) => (
                            <li
                                key={document.id}
                                className="flex flex-col gap-4 px-5 py-5 sm:flex-row sm:items-center sm:justify-between"
                            >
                                <div className="min-w-0">
                                    <h3 className="truncate font-medium text-slate-900">{document.title}</h3>
                                    {document.kind && document.size_bytes !== null && document.created_at && (
                                        <>
                                            <p className="mt-1 text-sm text-slate-600">
                                                {t.kindLabels[document.kind] ?? t.genericDocument} ·{' '}
                                                {formatVaultSizeBR(document.size_bytes)} ·{' '}
                                                {formatTimestampBR(document.created_at)}
                                            </p>
                                            <p className="mt-1 truncate text-xs text-slate-500">
                                                {document.case_label ?? document.contact_name ?? t.noLinkedRecord}
                                                {document.uploaded_by ? ` · ${t.sentBy(document.uploaded_by)}` : ''}
                                            </p>
                                        </>
                                    )}
                                    {document.sha256 && (
                                        <p className="mt-1 break-all text-xs text-slate-400">
                                            {t.sha256(document.sha256)}
                                        </p>
                                    )}
                                </div>
                                <div className="flex shrink-0 items-center gap-3">
                                    <a
                                        href={`/erp/juridico/documentos/arquivos/${document.id}`}
                                        className="text-sm font-semibold text-indigo-700 underline hover:text-indigo-900"
                                    >
                                        {t.download}
                                    </a>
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
                            </li>
                        ))}
                    </ul>
                )}
            </section>
        </ErpLayout>
    );
}
