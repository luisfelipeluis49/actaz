import { Head, Link, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';
import ErpLayout from '../../../layouts/ErpLayout';
import { formatDateBr, lgpdText } from '../../../i18n/lgpd';

interface RequestRow {
    id: number;
    contact_id: number | null;
    contact_name: string | null;
    request_type: string;
    channel: string;
    received_on: string;
    due_on: string;
    status: string;
    export_status: string | null;
    is_overdue: boolean;
    simplified_replied_at: number | null;
    revision: number;
}

interface ContactOption {
    id: number;
    name: string;
    email: string | null;
    contact_type: string;
}

interface Props {
    firm: { id: number; name: string };
    requests: RequestRow[];
    contacts: ContactOption[];
    today: string;
}

export default function LgpdRequests({ firm, requests, contacts, today }: Props) {
    const form = useForm({
        contact_id: contacts[0]?.id ? String(contacts[0].id) : '',
        request_type: 'acesso',
        channel: 'manual',
        received_on: today,
        simplified_immediate: false,
    });

    const handleSubmit = (e: FormEvent) => {
        e.preventDefault();
        form.post('/adm/lgpd', {
            preserveScroll: true,
        });
    };

    return (
        <ErpLayout firmName={firm.name} title={lgpdText.pageTitle}>
            <Head title={lgpdText.pageTitle} />

            <div className="space-y-6">
                <div>
                    <h1 className="text-2xl font-semibold text-slate-900">{lgpdText.pageTitle}</h1>
                    <p className="mt-1 text-sm text-slate-600">{lgpdText.pageSubtitle}</p>
                </div>

                <section className="rounded-xl border border-slate-200 bg-white p-5 shadow-sm">
                    <h2 className="text-base font-semibold text-slate-900">Registrar nova solicitação</h2>
                    <form onSubmit={handleSubmit} className="mt-4 grid gap-4 sm:grid-cols-2 lg:grid-cols-4">
                        <div>
                            <label htmlFor="lgpd-contact" className="block text-xs font-medium text-slate-700">
                                Titular (Contato)
                            </label>
                            <select
                                id="lgpd-contact"
                                value={form.data.contact_id}
                                onChange={(e) => form.setData('contact_id', e.target.value)}
                                className="mt-1 w-full rounded-lg border border-slate-300 px-3 py-2 text-sm"
                                required
                            >
                                <option value="">Selecione...</option>
                                {contacts.map((c) => (
                                    <option key={c.id} value={c.id}>
                                        {c.name} {c.email ? `(${c.email})` : ''}
                                    </option>
                                ))}
                            </select>
                            {form.errors.contact_id && (
                                <p className="mt-1 text-xs text-red-600">{form.errors.contact_id}</p>
                            )}
                        </div>

                        <div>
                            <label htmlFor="lgpd-type" className="block text-xs font-medium text-slate-700">
                                Tipo (Art. 18 LGPD)
                            </label>
                            <select
                                id="lgpd-type"
                                value={form.data.request_type}
                                onChange={(e) => form.setData('request_type', e.target.value)}
                                className="mt-1 w-full rounded-lg border border-slate-300 px-3 py-2 text-sm"
                            >
                                {Object.entries(lgpdText.requestTypes).map(([key, label]) => (
                                    <option key={key} value={key}>
                                        {label}
                                    </option>
                                ))}
                            </select>
                        </div>

                        <div>
                            <label htmlFor="lgpd-channel" className="block text-xs font-medium text-slate-700">
                                Canal de recebimento
                            </label>
                            <select
                                id="lgpd-channel"
                                value={form.data.channel}
                                onChange={(e) => form.setData('channel', e.target.value)}
                                className="mt-1 w-full rounded-lg border border-slate-300 px-3 py-2 text-sm"
                            >
                                {Object.entries(lgpdText.channels).map(([key, label]) => (
                                    <option key={key} value={key}>
                                        {label}
                                    </option>
                                ))}
                            </select>
                        </div>

                        <div>
                            <label htmlFor="lgpd-received" className="block text-xs font-medium text-slate-700">
                                Data do pedido
                            </label>
                            <input
                                id="lgpd-received"
                                type="date"
                                value={form.data.received_on}
                                onChange={(e) => form.setData('received_on', e.target.value)}
                                className="mt-1 w-full rounded-lg border border-slate-300 px-3 py-2 text-sm"
                            />
                        </div>

                        <div className="sm:col-span-2 lg:col-span-4 flex flex-wrap items-center justify-between gap-3 pt-1">
                            <label className="inline-flex items-center gap-2 text-sm text-slate-700">
                                <input
                                    type="checkbox"
                                    checked={form.data.simplified_immediate}
                                    onChange={(e) => form.setData('simplified_immediate', e.target.checked)}
                                    className="rounded border-slate-300"
                                />
                                Declaração simplificada imediata já entregue (art. 19, I)
                            </label>

                            <button
                                type="submit"
                                disabled={form.processing}
                                className="rounded-lg bg-slate-900 px-4 py-2 text-sm font-medium text-white hover:bg-slate-800 disabled:opacity-50"
                            >
                                Registrar solicitação
                            </button>
                        </div>
                    </form>
                </section>

                <section className="overflow-hidden rounded-xl border border-slate-200 bg-white shadow-sm">
                    <table className="min-w-full divide-y divide-slate-200 text-sm">
                        <thead className="bg-slate-50 text-left text-xs font-semibold uppercase tracking-wide text-slate-600">
                            <tr>
                                <th className="px-4 py-3">Protocolo</th>
                                <th className="px-4 py-3">Titular</th>
                                <th className="px-4 py-3">Tipo</th>
                                <th className="px-4 py-3">Canal</th>
                                <th className="px-4 py-3">Prazo legal (15 dias)</th>
                                <th className="px-4 py-3">Status</th>
                                <th className="px-4 py-3 text-right">Ações</th>
                            </tr>
                        </thead>
                        <tbody className="divide-y divide-slate-200">
                            {requests.length === 0 ? (
                                <tr>
                                    <td colSpan={7} className="px-4 py-6 text-center text-slate-500">
                                        Nenhuma solicitação LGPD registrada.
                                    </td>
                                </tr>
                            ) : (
                                requests.map((req) => (
                                    <tr key={req.id} className="hover:bg-slate-50">
                                        <td className="px-4 py-3 font-medium text-slate-900">#{req.id}</td>
                                        <td className="px-4 py-3 text-slate-700">
                                            {req.contact_name ?? 'Titular eliminado/anonimizado'}
                                        </td>
                                        <td className="px-4 py-3 text-slate-700">
                                            {lgpdText.requestTypes[req.request_type] ?? req.request_type}
                                        </td>
                                        <td className="px-4 py-3 text-slate-600">
                                            {lgpdText.channels[req.channel] ?? req.channel}
                                        </td>
                                        <td className="px-4 py-3">
                                            <div className="flex flex-wrap items-center gap-2">
                                                <span className="text-slate-700">{formatDateBr(req.due_on)}</span>
                                                {req.is_overdue && (
                                                    <span className="rounded-full bg-red-100 px-2 py-0.5 text-xs font-medium text-red-800">
                                                        {lgpdText.overdueBadge}
                                                    </span>
                                                )}
                                            </div>
                                        </td>
                                        <td className="px-4 py-3">
                                            <span className="rounded-full bg-slate-100 px-2.5 py-0.5 text-xs font-medium text-slate-800">
                                                {lgpdText.statuses[req.status] ?? req.status}
                                            </span>
                                        </td>
                                        <td className="px-4 py-3 text-right">
                                            <Link
                                                href={`/adm/lgpd/${req.id}`}
                                                className="font-medium text-slate-900 underline hover:text-slate-700"
                                            >
                                                Abrir
                                            </Link>
                                        </td>
                                    </tr>
                                ))
                            )}
                        </tbody>
                    </table>
                </section>
            </div>
        </ErpLayout>
    );
}
