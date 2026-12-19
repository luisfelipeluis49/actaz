import { Link, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';
import { whatsappText } from '../../i18n/whatsapp';
import { Badge, Button, cn } from '../ui';
import { crmField } from './Fields';
import { MessageMedia } from './WhatsappMedia';
import { OptInBadge, OptInControl } from './WhatsappOptIn';
import { TemplateComposer } from './WhatsappTemplateComposer';
import { formatTs, type MessageItem, type ThreadItem, type WhatsappTemplate } from './whatsapp-types';

export type { MessageItem, ThreadItem, WhatsappTemplate } from './whatsapp-types';

/** Thread list (solid scrolling list). The open thread is marked with `aria-current`. */
export function ThreadList({ threads, activeId }: { threads: ThreadItem[]; activeId?: number }) {
    return (
        <nav
            aria-label={whatsappText.inboxTitle}
            className="divide-y divide-border rounded-card border border-border bg-surface shadow-elev-1"
        >
            {threads.map((thread) => (
                <Link
                    key={thread.id}
                    href={`/erp/crm/whatsapp/${thread.id}`}
                    aria-current={activeId === thread.id ? 'page' : undefined}
                    className={cn(
                        'ax-focus-ring block p-4 transition-colors hover:bg-surface-subtle',
                        activeId === thread.id && 'bg-surface-subtle',
                    )}
                >
                    <div className="flex items-center justify-between gap-2">
                        <span className="truncate font-medium text-foreground">{thread.display_name}</span>
                        {thread.needs_human_attention && <Badge tone="warning">Humano</Badge>}
                    </div>
                    <div className="mt-1 flex items-center justify-between text-xs text-foreground-muted tabular-nums">
                        <span>{thread.phone}</span>
                        <span>{formatTs(thread.last_message_at)}</span>
                    </div>
                </Link>
            ))}
        </nav>
    );
}

function WindowBadge({ thread }: { thread: ThreadItem }) {
    if (thread.window_open) return <Badge tone="success">{whatsappText.inbox.windowOpen}</Badge>;
    return <Badge tone="neutral">{whatsappText.inbox.windowClosed}</Badge>;
}

function senderLabel(msg: MessageItem) {
    return msg.sender_kind === 'staff' && msg.sender_user_name
        ? `${whatsappText.inbox.senderKind.staff} (${msg.sender_user_name})`
        : whatsappText.inbox.senderKind[msg.sender_kind];
}

function Message({ msg }: { msg: MessageItem }) {
    const inbound = msg.direction === 'inbound';
    return (
        <div className={cn('flex flex-col', inbound ? 'items-start' : 'items-end')}>
            <div
                className={cn(
                    'max-w-[85%] rounded-card px-3.5 py-2.5 text-sm',
                    inbound
                        ? 'border border-border bg-surface-subtle text-foreground'
                        : 'bg-primary text-primary-foreground',
                )}
            >
                {msg.body && <p className="whitespace-pre-wrap">{msg.body}</p>}
                <MessageMedia msg={msg} />
            </div>
            <span className="mt-1 text-xs text-foreground-muted">
                {senderLabel(msg)} · {formatTs(msg.event_timestamp)}
            </span>
        </div>
    );
}

function ReplyForm({ thread }: { thread: ThreadItem }) {
    const replyForm = useForm({ body: '' });
    function handleReply(e: FormEvent) {
        e.preventDefault();
        replyForm.post(`/erp/crm/whatsapp/${thread.id}/reply`, {
            preserveScroll: true,
            onSuccess: () => replyForm.reset('body'),
        });
    }
    return (
        <>
            <form onSubmit={handleReply} className="flex gap-2">
                <input
                    type="text"
                    value={replyForm.data.body}
                    onChange={(e) => replyForm.setData('body', e.target.value)}
                    placeholder={whatsappText.inbox.replyPlaceholder}
                    aria-label={whatsappText.inbox.replyPlaceholder}
                    aria-invalid={replyForm.errors.body ? true : undefined}
                    className={`${crmField} flex-1`}
                    required
                />
                <Button type="submit" disabled={replyForm.processing}>
                    {whatsappText.actions.sendReply}
                </Button>
            </form>
            {replyForm.errors.body && (
                <p role="alert" className="mt-1 text-xs font-medium text-danger">
                    {replyForm.errors.body}
                </p>
            )}
        </>
    );
}

function ReplyArea({ thread }: { thread: ThreadItem }) {
    if (thread.opted_out) return <p className="text-xs text-danger">{whatsappText.inbox.replyDisabledOptOut}</p>;
    if (!thread.window_open) {
        return <p className="text-xs text-foreground-muted">{whatsappText.inbox.replyDisabledWindow}</p>;
    }
    return <ReplyForm thread={thread} />;
}

function ThreadHeader({ thread }: { thread: ThreadItem }) {
    return (
        <div className="flex flex-wrap items-center justify-between gap-2 border-b border-border p-4">
            <div>
                <h2 className="font-serif text-xl leading-tight text-foreground">{thread.display_name}</h2>
                <p className="text-xs text-foreground-muted">{thread.phone}</p>
            </div>
            <div className="flex flex-wrap items-center gap-2">
                <WindowBadge thread={thread} />
                <OptInBadge thread={thread} />
                <OptInControl thread={thread} />
            </div>
        </div>
    );
}

type ThreadPanelProps = { thread: ThreadItem; messages: MessageItem[]; templates?: WhatsappTemplate[] };

/** The open conversation: header, scrolling messages (solid), the 24h reply box and the template composer. */
export function ThreadPanel({ thread, messages, templates = [] }: ThreadPanelProps) {
    return (
        <>
            <ThreadHeader thread={thread} />
            <div className="max-h-[480px] flex-1 space-y-3 overflow-y-auto p-4">
                {messages.map((msg) => (
                    <Message key={msg.id} msg={msg} />
                ))}
            </div>
            <div className="space-y-3 border-t border-border p-4">
                <ReplyArea thread={thread} />
                <TemplateComposer key={thread.id} thread={thread} templates={templates} />
            </div>
        </>
    );
}
