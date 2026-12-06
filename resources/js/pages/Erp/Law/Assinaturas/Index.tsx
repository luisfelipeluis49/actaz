import { Head, router, useForm, usePage } from '@inertiajs/react';
import { type FormEvent, useState } from 'react';

import { buttonClass, controlClass } from '../../../../components/agenda/ui';
import { shortDigest, signatureStatusLabel, signaturesPtBR as t } from '../../../../i18n/signatures';
import ErpLayout from '../../../../layouts/ErpLayout';

interface SignerRow {
    position: number;
    name: string;
    email: string;
    status: string;
    signed_at: string | null;
}

interface RequestRow {
    id: number;
    status: string;
    revision: number;
    provider: string | null;
    document_title: string | null;
    document_sha256: string;
    vault_version_number: number;
    sent_at: string | null;
    signed_at: string | null;
    signed_sha256: string | null;
    created_at: string;
    signers: SignerRow[];
    can_send: boolean;
    can_consult: boolean;
    can_cancel: boolean;
}

interface EventRow {
    action: string;
    from_status: string | null;
    to_status: string | null;
    actor: string | null;
    created_at: string;
}

interface Props {
    firm: { id: number; name: string };
    rows: RequestRow[];
    selected: number | null;
    events: EventRow[];
    documents: { id: number; title: string }[];
    filters: { request: number | null };
    can_manage: boolean;
    signing_enabled: boolean;
}

const PAGE = '/erp/juridico/assinaturas';
const selectClass = controlClass;

export default function AssinaturasIndex({
    firm,
    rows,
    selected,
    events,
    documents,
    can_manage,
    signing_enabled,
}: Props) {
    const { status, errors } = usePage<{ status?: string; errors?: Record<string, string> }>().props;
    const toast = typeof status === 'string' ? status : null;
    const detail = rows.find((row) => row.id === selected) ?? null;

    return (
        <ErpLayout firmName={firm.name} title={t.pageTitle}>
            <Head title={`${t.pageTitle} — ActaZ`} />

            {toast && (
                <div
                    role="status"
                    className="mb-4 rounded-lg border border-emerald-200 bg-emerald-50 px-4 py-3 text-sm text-emerald-800"
                >
                    {toast}
                </div>
            )}
            {errors && Object.keys(errors).length > 0 && (
                <div
                    role="alert"
                    className="mb-4 rounded-lg border border-rose-200 bg-rose-50 px-4 py-3 text-sm text-rose-800"
                >
                    {Object.values(errors).join(' ')}
                </div>
            )}

            <p className="mb-4 max-w-3xl text-sm text-slate-600">{t.intro}</p>
            {!signing_enabled && (
                <p className="mb-4 rounded-lg border border-amber-200 bg-amber-50 px-4 py-3 text-sm text-amber-900">
                    {t.notConfigured}
                </p>
            )}

            {can_manage && signing_enabled && <CreateForm documents={documents} />}

            <div className="mt-6 grid gap-6 lg:grid-cols-2">
                <section aria-labelledby="signature-list-title" className="rounded-xl border border-slate-200 bg-white">
                    <h2
                        id="signature-list-title"
                        className="border-b border-slate-200 px-4 py-3 text-base font-semibold"
                    >
                        {t.listTitle}
                    </h2>
                    {rows.length === 0 ? (
                        <p className="px-4 py-6 text-sm text-slate-600">{t.empty}</p>
                    ) : (
                        <ul className="divide-y divide-slate-100">
                            {rows.map((row) => (
                                <li key={row.id}>
                                    <a
                                        href={`${PAGE}?request=${row.id}`}
                                        className={`block px-4 py-3 hover:bg-slate-50 ${row.id === selected ? 'bg-slate-50' : ''}`}
                                        aria-current={row.id === selected ? 'true' : undefined}
                                    >
                                        <div className="flex items-center justify-between gap-3">
                                            <span className="font-medium text-slate-900">
                                                {row.document_title ?? t.detail.document}
                                            </span>
                                            <span className="rounded-full bg-slate-100 px-2 py-0.5 text-xs text-slate-700">
                                                {signatureStatusLabel(row.status)}
                                            </span>
                                        </div>
                                        <div className="mt-1 text-xs text-slate-500">
                                            {row.signers.length}{' '}
                                            {row.signers.length === 1 ? 'signatário' : 'signatários'} · {row.created_at}
                                        </div>
                                    </a>
                                </li>
                            ))}
                        </ul>
                    )}
                    <p className="border-t border-slate-100 px-4 py-2 text-xs text-slate-500">{t.hidden}</p>
                </section>

                <section
                    aria-labelledby="signature-detail-title"
                    className="rounded-xl border border-slate-200 bg-white"
                >
                    <h2
                        id="signature-detail-title"
                        className="border-b border-slate-200 px-4 py-3 text-base font-semibold"
                    >
                        {detail ? (detail.document_title ?? t.detail.document) : t.detail.signers}
                    </h2>
                    {!detail ? (
                        <p className="px-4 py-6 text-sm text-slate-600">{t.empty}</p>
                    ) : (
                        <div className="space-y-5 px-4 py-4 text-sm">
                            <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-2">
                                <dt className="text-slate-500">{t.detail.version}</dt>
                                <dd>{detail.vault_version_number}</dd>
                                <dt className="text-slate-500">{t.detail.digest}</dt>
                                <dd className="font-mono text-xs break-all" title={detail.document_sha256}>
                                    {shortDigest(detail.document_sha256)}
                                </dd>
                                {detail.provider && (
                                    <>
                                        <dt className="text-slate-500">{t.detail.sentVia}</dt>
                                        <dd>{detail.provider}</dd>
                                    </>
                                )}
                                {detail.signed_sha256 && (
                                    <>
                                        <dt className="text-slate-500">{t.detail.signedHash}</dt>
                                        <dd className="font-mono text-xs break-all">
                                            {shortDigest(detail.signed_sha256)}
                                        </dd>
                                    </>
                                )}
                            </dl>

                            {detail.signers.length > 0 && (
                                <div>
                                    <h3 className="mb-1 font-semibold text-slate-800">{t.detail.signers}</h3>
                                    <ul className="space-y-1">
                                        {detail.signers.map((signer) => (
                                            <li key={signer.position} className="flex flex-wrap justify-between gap-2">
                                                <span>
                                                    {signer.name}{' '}
                                                    <span className="text-slate-500">({signer.email})</span>
                                                </span>
                                                <span className="text-slate-600">
                                                    {signatureStatusLabel(signer.status)}
                                                </span>
                                            </li>
                                        ))}
                                    </ul>
                                </div>
                            )}

                            {detail.can_send && <SendForm request={detail} />}

                            <div className="flex flex-wrap gap-2">
                                {detail.can_consult && (
                                    <button
                                        type="button"
                                        className={buttonClass.secondary}
                                        onClick={() =>
                                            router.post(`${PAGE}/${detail.id}/consultar`, {}, { preserveScroll: true })
                                        }
                                    >
                                        {t.consult}
                                    </button>
                                )}
                                {detail.can_cancel && (
                                    <button
                                        type="button"
                                        className={buttonClass.secondary}
                                        onClick={() =>
                                            router.post(
                                                `${PAGE}/${detail.id}/cancelamento`,
                                                { revision: String(detail.revision) },
                                                { preserveScroll: true },
                                            )
                                        }
                                    >
                                        {t.cancel.submit}
                                    </button>
                                )}
                            </div>

                            <div>
                                <h3 className="mb-1 font-semibold text-slate-800">{t.detail.events}</h3>
                                {events.length === 0 ? (
                                    <p className="text-slate-600">{t.detail.noEvents}</p>
                                ) : (
                                    <ol className="space-y-1 text-slate-700">
                                        {events.map((event, index) => (
                                            <li key={index}>
                                                <span className="text-slate-500">{event.created_at}</span> ·{' '}
                                                {event.action}
                                                {event.actor ? ` · ${event.actor}` : ''}
                                            </li>
                                        ))}
                                    </ol>
                                )}
                            </div>
                        </div>
                    )}
                </section>
            </div>
        </ErpLayout>
    );
}

function CreateForm({ documents }: { documents: { id: number; title: string }[] }) {
    const form = useForm({ vault_document_id: '', signers: '' });
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(PAGE, { preserveScroll: true });
    };
    return (
        <section aria-labelledby="signature-create-title" className="rounded-xl border border-slate-200 bg-white p-4">
            <h2 id="signature-create-title" className="mb-3 text-base font-semibold">
                {t.create.title}
            </h2>
            {documents.length === 0 ? (
                <p className="text-sm text-slate-600">{t.create.noDocuments}</p>
            ) : (
                <form onSubmit={submit} className="grid gap-3 md:grid-cols-2">
                    <div className="flex flex-col gap-1">
                        <label htmlFor="sig-document" className="text-sm font-medium text-slate-700">
                            {t.create.document}
                        </label>
                        <select
                            id="sig-document"
                            className={selectClass}
                            value={form.data.vault_document_id}
                            onChange={(e) => form.setData('vault_document_id', e.target.value)}
                            required
                        >
                            <option value="">{t.create.chooseDocument}</option>
                            {documents.map((doc) => (
                                <option key={doc.id} value={doc.id}>
                                    {doc.title}
                                </option>
                            ))}
                        </select>
                    </div>
                    <div className="flex flex-col gap-1">
                        <label htmlFor="sig-signers" className="text-sm font-medium text-slate-700">
                            {t.create.signers}
                        </label>
                        <textarea
                            id="sig-signers"
                            className={controlClass}
                            rows={3}
                            value={form.data.signers}
                            onChange={(e) => form.setData('signers', e.target.value)}
                            placeholder="Maria Silva | maria.silva@example.com.br"
                            required
                        />
                        <span className="text-xs text-slate-500">{t.create.signersHint}</span>
                    </div>
                    <div className="md:col-span-2">
                        <button type="submit" className={buttonClass.primary} disabled={form.processing}>
                            {t.create.submit}
                        </button>
                    </div>
                </form>
            )}
        </section>
    );
}

function SendForm({ request }: { request: RequestRow }) {
    const form = useForm({ revision: String(request.revision), confirmed_sha256: '' });
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(`${PAGE}/${request.id}/envio`, { preserveScroll: true });
    };
    const [acknowledged, setAcknowledged] = useState(false);
    return (
        <form onSubmit={submit} className="space-y-3 rounded-lg border border-slate-200 bg-slate-50 p-4">
            <h3 className="font-semibold text-slate-800">{t.send.title}</h3>
            <p className="text-slate-700">{t.send.explain}</p>
            <p className="font-mono text-xs break-all text-slate-800" aria-label={t.detail.digest}>
                {request.document_sha256}
            </p>
            <div className="flex flex-col gap-1">
                <label htmlFor="sig-confirm" className="text-sm font-medium text-slate-700">
                    {t.send.confirm}
                </label>
                <input
                    id="sig-confirm"
                    className={controlClass}
                    value={form.data.confirmed_sha256}
                    onChange={(e) => form.setData('confirmed_sha256', e.target.value.trim())}
                    autoComplete="off"
                    spellCheck={false}
                    required
                />
            </div>
            <label className="flex items-center gap-2 text-slate-700">
                <input type="checkbox" checked={acknowledged} onChange={(e) => setAcknowledged(e.target.checked)} />
                {t.send.ack}
            </label>
            <button
                type="submit"
                className={buttonClass.primary}
                disabled={form.processing || !acknowledged || form.data.confirmed_sha256.length !== 64}
            >
                {t.send.submit}
            </button>
        </form>
    );
}
