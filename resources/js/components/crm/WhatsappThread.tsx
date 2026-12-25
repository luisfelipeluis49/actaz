import { Link } from '@inertiajs/react';
import { useRef } from 'react';

import { chatText as text } from '../../i18n/crm-inbox';
import { whatsappText } from '../../i18n/whatsapp';
import { Lively, type ThumbTrail } from '../motion';
import { Avatar, Badge, buttonClasses, Notice } from '../ui';
import { shortMoment } from './dates';
import { SplitDetail, SplitRow, splitRow } from './SplitView';
import { Messages } from './WhatsappMessages';
import { OptInBadge, OptInControl } from './WhatsappOptIn';
import { ReplyArea } from './WhatsappReply';
import type { MessageItem, ThreadItem, WhatsappTemplate } from './whatsapp-types';

export type { MessageItem, ThreadItem, WhatsappTemplate } from './whatsapp-types';

type ThreadListProps = { threads: ThreadItem[]; activeId?: number };

/** Every conversation, the latest first. The open one is marked with `aria-current`. */
export function ThreadList({ threads, activeId }: ThreadListProps) {
    const trail: ThumbTrail = useRef(null);
    return (
        <nav aria-label={whatsappText.inboxTitle}>
            <Lively className="relative space-y-1">
                {threads.map((thread) => {
                    const current = thread.id === activeId;
                    return (
                        <li key={thread.id} className="list-none">
                            <Link
                                href={`/erp/crm/whatsapp/${thread.id}`}
                                preserveState
                                preserveScroll
                                aria-current={current ? 'page' : undefined}
                                className={splitRow}
                            >
                                <SplitRow
                                    current={current}
                                    trail={trail}
                                    lead={<Avatar name={thread.display_name} size="md" />}
                                    title={thread.display_name}
                                    note={
                                        thread.needs_human_attention ? (
                                            <Badge tone="warning">{text.waiting}</Badge>
                                        ) : (
                                            thread.phone
                                        )
                                    }
                                    time={thread.last_message_at ? shortMoment(thread.last_message_at) : ''}
                                />
                            </Link>
                        </li>
                    );
                })}
            </Lively>
        </nav>
    );
}

function ThreadHeader({ thread }: { thread: ThreadItem }) {
    const { contact_id, display_name, phone, window_open } = thread;
    const { inbox } = whatsappText;
    return (
        <div className="space-y-3">
            <div className="flex items-center gap-3">
                <Avatar name={display_name} size="md" />
                <div className="min-w-0 flex-1">
                    <h2 className="truncate text-[1.0625rem] leading-snug font-semibold">{display_name}</h2>
                    <p className="text-sm text-foreground-muted tabular-nums">{phone}</p>
                </div>
                {contact_id !== null && (
                    <Link href={`/erp/crm/contacts/${contact_id}`} className={buttonClasses('secondary', 'sm')}>
                        {text.openContact}
                    </Link>
                )}
            </div>
            <div className="flex min-h-8 flex-wrap items-center gap-2">
                {/* After an opt-out the server closes the window for replies: saying it expired would be wrong. */}
                {!thread.opted_out && (
                    <Badge tone={window_open ? 'success' : 'neutral'}>
                        {window_open ? inbox.windowOpen : inbox.windowClosed}
                    </Badge>
                )}
                <OptInBadge thread={thread} />
                <OptInControl thread={thread} />
            </div>
            {thread.number_left && <Notice tone="warning">{inbox.numberLeft(display_name)}</Notice>}
        </div>
    );
}

type ThreadPanelProps = { thread: ThreadItem; messages: MessageItem[]; templates?: WhatsappTemplate[] };

/** The open conversation: who it is, what was said, and what may be sent now. */
export function ThreadPanel({ thread, messages, templates = [] }: ThreadPanelProps) {
    return (
        <SplitDetail
            id={thread.id}
            label={text.conversation(thread.display_name)}
            header={<ThreadHeader thread={thread} />}
            footer={<ReplyArea thread={thread} templates={templates} />}
            ownFooter
            fromEnd
        >
            <Messages messages={messages} />
        </SplitDetail>
    );
}
