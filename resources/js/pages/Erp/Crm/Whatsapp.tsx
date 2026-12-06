import { Link, useForm } from '@inertiajs/react';
import ErpLayout from '../../../layouts/ErpLayout';
import { whatsappText } from '../../../i18n/whatsapp';

interface FirmProp {
    id: number;
    name: string;
}

interface ThreadItem {
    id: number;
    contact_id: number | null;
    display_name: string;
    phone: string;
    window_open: boolean;
    window_expires_at: number | null;
    opted_out: boolean;
    needs_human_attention: boolean;
    last_message_at: number | null;
}

interface MessageItem {
    id: number;
    direction: 'inbound' | 'outbound';
    message_type: string;
    sender_kind: 'contact' | 'assistant' | 'staff' | 'system';
    sender_user_name: string | null;
    body: string;
    template_name: string | null;
    event_timestamp: number;
    delivery_status: string;
}

interface Props {
    firm: FirmProp;
    threads: ThreadItem[];
    active_thread: ThreadItem | null;
    messages: MessageItem[];
}

function formatTs(ts: number | null): string {
    if (!ts) return '—';
    return new Intl.DateTimeFormat('pt-BR', {
        dateStyle: 'short',
        timeStyle: 'short',
        timeZone: 'America/Sao_Paulo',
    }).format(new Date(ts * 1000));
}

export default function CrmWhatsapp({ firm, threads, active_thread, messages }: Props) {
    const replyForm = useForm({ body: '' });

    function handleReply(e: React.FormEvent) {
        e.preventDefault();
        if (!active_thread) return;
        replyForm.post(`/erp/crm/whatsapp/${active_thread.id}/reply`, {
            preserveScroll: true,
            onSuccess: () => replyForm.reset('body'),
        });
    }

    return (
        <ErpLayout firmName={firm.name} title={whatsappText.inboxTitle}>
            <div className="space-y-4">
                <div>
                    <h1 className="text-2xl font-semibold text-slate-900">{whatsappText.inboxTitle}</h1>
                    <p className="mt-1 text-sm text-slate-600">{whatsappText.inboxSubtitle}</p>
                </div>

                {threads.length === 0 ? (
                    <div className="rounded-xl border border-slate-200 bg-white p-8 text-center text-sm text-slate-600">
                        {whatsappText.inbox.noThreads}
                    </div>
                ) : (
                    <div className="grid grid-cols-1 gap-4 lg:grid-cols-3">
                        <div className="rounded-xl border border-slate-200 bg-white divide-y divide-slate-100">
                            {threads.map((thread) => {
                                const selected = active_thread?.id === thread.id;
                                return (
                                    <Link
                                        key={thread.id}
                                        href={`/erp/crm/whatsapp/${thread.id}`}
                                        className={`block p-4 transition hover:bg-slate-50 ${
                                            selected ? 'bg-slate-100' : ''
                                        }`}
                                    >
                                        <div className="flex items-center justify-between gap-2">
                                            <span className="font-medium text-slate-900 truncate">
                                                {thread.display_name}
                                            </span>
                                            {thread.needs_human_attention && (
                                                <span className="rounded-full bg-amber-100 px-2 py-0.5 text-[11px] font-medium text-amber-800">
                                                    Humano
                                                </span>
                                            )}
                                        </div>
                                        <div className="mt-1 flex items-center justify-between text-xs text-slate-500">
                                            <span>{thread.phone}</span>
                                            <span>{formatTs(thread.last_message_at)}</span>
                                        </div>
                                    </Link>
                                );
                            })}
                        </div>

                        <div className="lg:col-span-2 rounded-xl border border-slate-200 bg-white flex flex-col">
                            {!active_thread ? (
                                <div className="p-8 text-center text-sm text-slate-500">
                                    {whatsappText.inbox.selectThread}
                                </div>
                            ) : (
                                <>
                                    <div className="border-b border-slate-100 p-4 flex flex-wrap items-center justify-between gap-2">
                                        <div>
                                            <h2 className="font-semibold text-slate-900">
                                                {active_thread.display_name}
                                            </h2>
                                            <p className="text-xs text-slate-500">{active_thread.phone}</p>
                                        </div>
                                        <div className="flex flex-wrap gap-2">
                                            {active_thread.opted_out ? (
                                                <span className="rounded-full bg-rose-50 px-2.5 py-0.5 text-xs font-medium text-rose-700">
                                                    {whatsappText.inbox.optedOut}
                                                </span>
                                            ) : active_thread.window_open ? (
                                                <span className="rounded-full bg-emerald-50 px-2.5 py-0.5 text-xs font-medium text-emerald-700">
                                                    {whatsappText.inbox.windowOpen}
                                                </span>
                                            ) : (
                                                <span className="rounded-full bg-slate-100 px-2.5 py-0.5 text-xs font-medium text-slate-700">
                                                    {whatsappText.inbox.windowClosed}
                                                </span>
                                            )}
                                        </div>
                                    </div>

                                    <div className="flex-1 space-y-3 p-4 max-h-[480px] overflow-y-auto">
                                        {messages.map((msg) => {
                                            const isInbound = msg.direction === 'inbound';
                                            const senderLabel =
                                                msg.sender_kind === 'staff' && msg.sender_user_name
                                                    ? `${whatsappText.inbox.senderKind.staff} (${msg.sender_user_name})`
                                                    : whatsappText.inbox.senderKind[msg.sender_kind];
                                            return (
                                                <div
                                                    key={msg.id}
                                                    className={`flex flex-col ${
                                                        isInbound ? 'items-start' : 'items-end'
                                                    }`}
                                                >
                                                    <div
                                                        className={`max-w-[85%] rounded-xl px-3.5 py-2.5 text-sm ${
                                                            isInbound
                                                                ? 'bg-slate-100 text-slate-900'
                                                                : 'bg-slate-900 text-white'
                                                        }`}
                                                    >
                                                        <p className="whitespace-pre-wrap">{msg.body}</p>
                                                    </div>
                                                    <span className="mt-1 text-[11px] text-slate-500">
                                                        {senderLabel} · {formatTs(msg.event_timestamp)}
                                                    </span>
                                                </div>
                                            );
                                        })}
                                    </div>

                                    <div className="border-t border-slate-100 p-4">
                                        {active_thread.opted_out ? (
                                            <p className="text-xs text-rose-600">
                                                {whatsappText.inbox.replyDisabledOptOut}
                                            </p>
                                        ) : !active_thread.window_open ? (
                                            <p className="text-xs text-slate-500">
                                                {whatsappText.inbox.replyDisabledWindow}
                                            </p>
                                        ) : (
                                            <form onSubmit={handleReply} className="flex gap-2">
                                                <input
                                                    type="text"
                                                    value={replyForm.data.body}
                                                    onChange={(e) => replyForm.setData('body', e.target.value)}
                                                    placeholder={whatsappText.inbox.replyPlaceholder}
                                                    className="flex-1 rounded-lg border border-slate-300 px-3 py-2 text-sm"
                                                    required
                                                />
                                                <button
                                                    type="submit"
                                                    disabled={replyForm.processing}
                                                    className="rounded-lg bg-slate-900 px-4 py-2 text-sm font-medium text-white hover:bg-slate-800 disabled:opacity-50"
                                                >
                                                    {whatsappText.actions.sendReply}
                                                </button>
                                            </form>
                                        )}
                                        {replyForm.errors.body && (
                                            <p className="mt-1 text-xs text-rose-600">{replyForm.errors.body}</p>
                                        )}
                                    </div>
                                </>
                            )}
                        </div>
                    </div>
                )}
            </div>
        </ErpLayout>
    );
}
