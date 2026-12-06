import { Link, router } from '@inertiajs/react';
import { useState } from 'react';
import ErpLayout from '../../../layouts/ErpLayout';
import { captureText } from '../../../i18n/capture';

interface FirmProp {
    id: number;
    name: string;
}

interface MemberOption {
    user_id: number;
    name: string;
}

interface InboxEntry {
    id: number;
    contact_id: number;
    contact_name: string;
    contact_type: string;
    interaction_id: number | null;
    channel: keyof typeof captureText.channels;
    entry_point: string | null;
    whatsapp_thread_id: number | null;
    portal_requirement_id: number | null;
    portal_case_id: number | null;
    status: 'pending' | 'handled';
    assigned_user_id: number | null;
    assigned_user_name: string | null;
    assigned_at: number | null;
    handled_by_user_id: number | null;
    handled_by_user_name: string | null;
    handled_at: number | null;
    potential_duplicate: boolean;
    duplicate_candidate_ids: number[];
    needs_human_reply: boolean;
    matched_by: string | null;
    revision: number;
    captured_at: number;
}

interface Props {
    firm: FirmProp;
    entries: InboxEntry[];
    members: MemberOption[];
    can_manage: boolean;
    filters: {
        canal: string | null;
        status: string | null;
        atribuido: string | null;
        duplicado: boolean;
        resposta: boolean;
    };
}

function formatTs(ts: number): string {
    return new Intl.DateTimeFormat('pt-BR', {
        dateStyle: 'short',
        timeStyle: 'short',
        timeZone: 'America/Sao_Paulo',
    }).format(new Date(ts * 1000));
}

function channelBadgeClass(channel: string): string {
    switch (channel) {
        case 'whatsapp':
            return 'bg-emerald-100 text-emerald-800';
        case 'website_form':
            return 'bg-sky-100 text-sky-800';
        case 'website_chatbot':
            return 'bg-indigo-100 text-indigo-800';
        case 'client_portal':
            return 'bg-violet-100 text-violet-800';
        default:
            return 'bg-slate-100 text-slate-800';
    }
}

export default function CrmCapture({ firm, entries, members, can_manage, filters }: Props) {
    const [canal, setCanal] = useState(filters.canal ?? '');
    const [status, setStatus] = useState(filters.status ?? '');
    const [atribuido, setAtribuido] = useState(filters.atribuido ?? '');
    const [duplicado, setDuplicado] = useState(filters.duplicado);
    const [resposta, setResposta] = useState(filters.resposta);

    function applyFilters(e: React.FormEvent) {
        e.preventDefault();
        const params: Record<string, string> = {};
        if (canal) params.canal = canal;
        if (status) params.status = status;
        if (atribuido) params.atribuido = atribuido;
        if (duplicado) params.duplicado = '1';
        if (resposta) params.resposta = '1';
        router.get('/erp/crm/captura', params, { preserveState: true, preserveScroll: true });
    }

    function clearFilters() {
        setCanal('');
        setStatus('');
        setAtribuido('');
        setDuplicado(false);
        setResposta(false);
        router.get('/erp/crm/captura');
    }

    function assignEntry(entry: InboxEntry, nextUserId: string) {
        router.post(
            `/erp/crm/captura/${entry.id}/atribuir`,
            {
                assigned_user_id: nextUserId ? Number(nextUserId) : null,
                expected_revision: entry.revision,
            },
            { preserveScroll: true },
        );
    }

    function toggleStatus(entry: InboxEntry) {
        const nextStatus = entry.status === 'pending' ? 'handled' : 'pending';
        router.post(
            `/erp/crm/captura/${entry.id}/status`,
            {
                status: nextStatus,
                expected_revision: entry.revision,
            },
            { preserveScroll: true },
        );
    }

    return (
        <ErpLayout firmName={firm.name} title={captureText.title}>
            <div className="space-y-4">
                <div>
                    <h1 className="text-2xl font-semibold text-slate-900">{captureText.title}</h1>
                    <p className="mt-1 text-sm text-slate-600">{captureText.subtitle}</p>
                </div>

                <form
                    onSubmit={applyFilters}
                    className="rounded-xl border border-slate-200 bg-white p-4 grid grid-cols-1 gap-3 md:grid-cols-5 items-end"
                >
                    <label className="block text-xs font-medium text-slate-700">
                        {captureText.filters.channel}
                        <select
                            value={canal}
                            onChange={(e) => setCanal(e.target.value)}
                            className="mt-1 block w-full rounded-lg border border-slate-300 px-3 py-2 text-sm"
                        >
                            <option value="">{captureText.channels.all}</option>
                            <option value="website_form">{captureText.channels.website_form}</option>
                            <option value="website_chatbot">{captureText.channels.website_chatbot}</option>
                            <option value="whatsapp">{captureText.channels.whatsapp}</option>
                            <option value="client_portal">{captureText.channels.client_portal}</option>
                            <option value="manual">{captureText.channels.manual}</option>
                        </select>
                    </label>

                    <label className="block text-xs font-medium text-slate-700">
                        {captureText.filters.status}
                        <select
                            value={status}
                            onChange={(e) => setStatus(e.target.value)}
                            className="mt-1 block w-full rounded-lg border border-slate-300 px-3 py-2 text-sm"
                        >
                            <option value="">{captureText.statuses.all}</option>
                            <option value="pending">{captureText.statuses.pending}</option>
                            <option value="handled">{captureText.statuses.handled}</option>
                        </select>
                    </label>

                    <label className="block text-xs font-medium text-slate-700">
                        {captureText.filters.assigned}
                        <select
                            value={atribuido}
                            onChange={(e) => setAtribuido(e.target.value)}
                            className="mt-1 block w-full rounded-lg border border-slate-300 px-3 py-2 text-sm"
                        >
                            <option value="">{captureText.assignedFilters.all}</option>
                            <option value="me">{captureText.assignedFilters.me}</option>
                            <option value="unassigned">{captureText.assignedFilters.unassigned}</option>
                            {members.map((m) => (
                                <option key={m.user_id} value={String(m.user_id)}>
                                    {m.name}
                                </option>
                            ))}
                        </select>
                    </label>

                    <div className="space-y-1.5 text-xs text-slate-700">
                        <label className="flex items-center gap-2">
                            <input
                                type="checkbox"
                                checked={duplicado}
                                onChange={(e) => setDuplicado(e.target.checked)}
                                className="rounded border-slate-300"
                            />
                            <span>{captureText.filters.onlyDuplicates}</span>
                        </label>
                        <label className="flex items-center gap-2">
                            <input
                                type="checkbox"
                                checked={resposta}
                                onChange={(e) => setResposta(e.target.checked)}
                                className="rounded border-slate-300"
                            />
                            <span>{captureText.filters.onlyNeedsReply}</span>
                        </label>
                    </div>

                    <div className="flex gap-2 justify-end">
                        <button
                            type="button"
                            onClick={clearFilters}
                            className="rounded-lg border border-slate-300 px-3 py-2 text-sm text-slate-700 hover:bg-slate-50"
                        >
                            {captureText.filters.clear}
                        </button>
                        <button
                            type="submit"
                            className="rounded-lg bg-slate-900 px-4 py-2 text-sm font-medium text-white hover:bg-slate-800"
                        >
                            {captureText.filters.apply}
                        </button>
                    </div>
                </form>

                {entries.length === 0 ? (
                    <div className="rounded-xl border border-slate-200 bg-white p-8 text-center text-sm text-slate-600">
                        {captureText.empty}
                    </div>
                ) : (
                    <div className="divide-y divide-slate-200 rounded-xl border border-slate-200 bg-white">
                        {entries.map((entry) => (
                            <div
                                key={entry.id}
                                className="p-4 flex flex-col gap-3 md:flex-row md:items-center md:justify-between"
                            >
                                <div className="space-y-1">
                                    <div className="flex flex-wrap items-center gap-2">
                                        <span
                                            className={`rounded-full px-2.5 py-0.5 text-xs font-medium ${channelBadgeClass(entry.channel)}`}
                                        >
                                            {captureText.channels[entry.channel] ?? entry.channel}
                                        </span>
                                        <span
                                            className={`rounded-full px-2.5 py-0.5 text-xs font-medium ${
                                                entry.status === 'handled'
                                                    ? 'bg-slate-100 text-slate-700'
                                                    : 'bg-amber-50 text-amber-800'
                                            }`}
                                        >
                                            {entry.status === 'handled'
                                                ? captureText.statuses.handled
                                                : captureText.statuses.pending}
                                        </span>
                                        {entry.potential_duplicate && (
                                            <span className="rounded-full bg-rose-100 px-2.5 py-0.5 text-xs font-medium text-rose-800">
                                                {captureText.markers.potentialDuplicate}
                                            </span>
                                        )}
                                        {entry.needs_human_reply && (
                                            <span className="rounded-full bg-amber-100 px-2.5 py-0.5 text-xs font-medium text-amber-900">
                                                {captureText.markers.needsHumanReply}
                                            </span>
                                        )}
                                    </div>

                                    <div className="flex flex-wrap items-center gap-2 text-sm">
                                        <Link
                                            href={`/erp/crm/contacts/${entry.contact_id}`}
                                            className="font-semibold text-slate-900 hover:underline"
                                        >
                                            {entry.contact_name}
                                        </Link>
                                        {entry.entry_point && (
                                            <span className="text-xs text-slate-500">({entry.entry_point})</span>
                                        )}
                                        <span className="text-xs text-slate-500">{formatTs(entry.captured_at)}</span>
                                    </div>

                                    <div className="flex flex-wrap gap-3 text-xs">
                                        <Link
                                            href={`/erp/crm/contacts/${entry.contact_id}`}
                                            className="text-sky-700 hover:underline"
                                        >
                                            {captureText.actions.openContact}
                                        </Link>
                                        {entry.whatsapp_thread_id && (
                                            <Link
                                                href={`/erp/crm/whatsapp/${entry.whatsapp_thread_id}`}
                                                className="text-emerald-700 hover:underline"
                                            >
                                                {captureText.actions.openWhatsapp}
                                            </Link>
                                        )}
                                        {entry.portal_case_id && (
                                            <Link
                                                href={`/erp/juridico/cases/${entry.portal_case_id}`}
                                                className="text-violet-700 hover:underline"
                                            >
                                                {captureText.actions.openPortalRequest}
                                            </Link>
                                        )}
                                    </div>
                                </div>

                                {can_manage && (
                                    <div className="flex flex-wrap items-center gap-2">
                                        <select
                                            aria-label={captureText.filters.assigned}
                                            value={entry.assigned_user_id ? String(entry.assigned_user_id) : ''}
                                            onChange={(e) => assignEntry(entry, e.target.value)}
                                            className="rounded-lg border border-slate-300 px-2.5 py-1.5 text-xs"
                                        >
                                            <option value="">{captureText.actions.assignPlaceholder}</option>
                                            {members.map((m) => (
                                                <option key={m.user_id} value={String(m.user_id)}>
                                                    {m.name}
                                                </option>
                                            ))}
                                        </select>
                                        <button
                                            type="button"
                                            onClick={() => toggleStatus(entry)}
                                            className="rounded-lg border border-slate-300 px-3 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-50"
                                        >
                                            {entry.status === 'pending'
                                                ? captureText.actions.markHandled
                                                : captureText.actions.reopen}
                                        </button>
                                    </div>
                                )}
                            </div>
                        ))}
                    </div>
                )}
            </div>
        </ErpLayout>
    );
}
