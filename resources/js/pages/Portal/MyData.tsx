import { Head, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';
import PortalLayout from '../../layouts/PortalLayout';
import { formatDateBr, lgpdText } from '../../i18n/lgpd';

interface PortalRequestItem {
    id: number;
    request_type: string;
    received_on: string;
    due_on: string;
    status: string;
    response_text: string | null;
    response_sent_at: number | null;
    export_status: string | null;
    export_expires_at: number | null;
    can_download_export: boolean;
}

interface Props {
    firm: { name: string };
    contact_name: string;
    contact_email: string | null;
    requests: PortalRequestItem[];
}

export default function MyData({ firm, contact_name, requests }: Props) {
    const form = useForm({
        request_type: 'acesso',
    });

    const submit = (e: FormEvent) => {
        e.preventDefault();
        form.post('/portal/meus-dados', { preserveScroll: true });
    };

    return (
        <PortalLayout title={lgpdText.portal.title} firmName={firm.name} authenticated contactName={contact_name}>
            <Head title={lgpdText.portal.title} />

            <div className="space-y-6">
                <div>
                    <h1 className="text-2xl font-semibold text-slate-900">{lgpdText.portal.title}</h1>
                    <p className="mt-1 text-sm text-slate-600">{lgpdText.portal.subtitle}</p>
                </div>

                <section className="rounded-xl border border-slate-200 bg-white p-5 shadow-sm">
                    <h2 className="text-base font-semibold text-slate-900">{lgpdText.portal.newRequestTitle}</h2>
                    <form onSubmit={submit} className="mt-4 flex flex-wrap items-end gap-3">
                        <div className="min-w-[260px] flex-1">
                            <label htmlFor="portal-lgpd-type" className="block text-xs font-medium text-slate-700">
                                Tipo de solicitação
                            </label>
                            <select
                                id="portal-lgpd-type"
                                value={form.data.request_type}
                                onChange={(e) => form.setData('request_type', e.target.value)}
                                className="mt-1 w-full rounded-lg border border-slate-300 px-3 py-2 text-sm"
                            >
                                {lgpdText.portalRequestTypes.map((opt) => (
                                    <option key={opt.value} value={opt.value}>
                                        {opt.label}
                                    </option>
                                ))}
                            </select>
                        </div>

                        <button
                            type="submit"
                            disabled={form.processing}
                            className="rounded-lg bg-slate-900 px-4 py-2 text-sm font-medium text-white hover:bg-slate-800 disabled:opacity-50"
                        >
                            {lgpdText.portal.submitLabel}
                        </button>
                    </form>
                </section>

                <section className="rounded-xl border border-slate-200 bg-white p-5 shadow-sm">
                    <h2 className="text-base font-semibold text-slate-900">{lgpdText.portal.requestsTitle}</h2>
                    {requests.length === 0 ? (
                        <p className="mt-3 text-sm text-slate-500">{lgpdText.portal.empty}</p>
                    ) : (
                        <div className="mt-4 space-y-4">
                            {requests.map((req) => (
                                <div key={req.id} className="rounded-lg border border-slate-200 p-4 space-y-2">
                                    <div className="flex flex-wrap items-center justify-between gap-2">
                                        <span className="font-medium text-slate-900">
                                            #{req.id} — {lgpdText.requestTypes[req.request_type] ?? req.request_type}
                                        </span>
                                        <span className="rounded-full bg-slate-100 px-2.5 py-0.5 text-xs font-medium text-slate-800">
                                            {lgpdText.statuses[req.status] ?? req.status}
                                        </span>
                                    </div>
                                    <p className="text-xs text-slate-500">
                                        Registrada em {formatDateBr(req.received_on)} · Prazo legal:{' '}
                                        {formatDateBr(req.due_on)}
                                    </p>
                                    {req.response_text && (
                                        <div className="rounded-md bg-slate-50 p-3 text-sm text-slate-800">
                                            {req.response_text}
                                        </div>
                                    )}
                                    {req.can_download_export && (
                                        <div>
                                            <a
                                                href={`/portal/meus-dados/${req.id}/download`}
                                                className="inline-flex items-center rounded-lg bg-slate-900 px-3 py-1.5 text-xs font-medium text-white hover:bg-slate-800"
                                            >
                                                {lgpdText.portal.downloadExport}
                                            </a>
                                        </div>
                                    )}
                                </div>
                            ))}
                        </div>
                    )}
                </section>
            </div>
        </PortalLayout>
    );
}
