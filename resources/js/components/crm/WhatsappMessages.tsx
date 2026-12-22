import { chatText as text } from '../../i18n/crm-inbox';
import { whatsappText } from '../../i18n/whatsapp';
import { cn } from '../ui';
import { asLocalInput, isoOf, shortMoment, today } from './dates';
import { MessageMedia } from './WhatsappMedia';
import type { MessageItem } from './whatsapp-types';

type Moment = { day: string; time: string };

/** The message's day and hour in Brasília. */
function momentOf({ event_timestamp }: MessageItem): Moment {
    const [day, time] = asLocalInput(new Date(isoOf(event_timestamp))).split('T');
    return { day, time };
}

const DAY_MS = 86_400_000;

function dayName(day: string, seconds: number): string {
    if (day === today()) return text.today;
    const yesterday = asLocalInput(new Date(Date.now() - DAY_MS)).slice(0, 10);
    return day === yesterday ? text.yesterday : shortMoment(seconds);
}

/** The contact is named in the header; on this side it matters who of the firm wrote. */
function senderOf({ sender_kind, sender_user_name }: MessageItem): string | null {
    if (sender_kind === 'contact') return null;
    return (sender_kind === 'staff' && sender_user_name) || whatsappText.inbox.senderKind[sender_kind];
}

const LOOKS: Record<MessageItem['sender_kind'], string> = {
    contact: 'rounded-bl-md bg-surface-subtle text-foreground',
    staff: 'rounded-br-md bg-primary text-primary-foreground',
    assistant: 'rounded-br-md bg-success-subtle text-success-emphasis',
    system: 'rounded-br-md bg-neutral-subtle text-neutral-emphasis',
};

function Message({ msg, first }: { msg: MessageItem; first: boolean }) {
    const inbound = msg.direction === 'inbound';
    const sender = first ? senderOf(msg) : null;
    return (
        <div
            data-message={msg.id}
            className={cn('flex flex-col', inbound ? 'items-start' : 'items-end', first ? 'pt-3' : 'pt-1')}
        >
            {sender && <p className="mb-1 px-1 text-xs text-foreground-muted">{sender}</p>}
            <div
                className={cn(
                    'relative max-w-[min(85%,36rem)] rounded-[1.125rem] px-3.5 pt-2 text-sm leading-relaxed',
                    msg.media_status ? 'pb-7' : 'pb-2',
                    LOOKS[msg.sender_kind],
                )}
            >
                {msg.body && (
                    <p className="[overflow-wrap:anywhere] whitespace-pre-wrap">
                        {msg.body}
                        {/* Room for the hour at the end of the last line. */}
                        <span aria-hidden="true" className="inline-block w-11" />
                    </p>
                )}
                <MessageMedia msg={msg} />
                <time
                    dateTime={isoOf(msg.event_timestamp)}
                    className="absolute right-3.5 bottom-1.5 text-[0.6875rem] leading-5 tabular-nums"
                >
                    {momentOf(msg).time}
                </time>
            </div>
        </div>
    );
}

const sameSender = (a: MessageItem, b: MessageItem) =>
    a.sender_kind === b.sender_kind && a.sender_user_name === b.sender_user_name;

/** The conversation by day; what one person says in a row stays together. */
export function Messages({ messages }: { messages: MessageItem[] }) {
    if (messages.length === 0) return <p className="text-sm text-foreground-muted">{text.noMessages}</p>;
    return messages.map((msg, index) => {
        const previous = messages[index - 1];
        const { day } = momentOf(msg);
        const newDay = !previous || momentOf(previous).day !== day;
        return (
            <div key={msg.id}>
                {newDay && (
                    <p className="pt-4 pb-1 text-center text-xs font-medium text-foreground-muted">
                        {dayName(day, msg.event_timestamp)}
                    </p>
                )}
                <Message msg={msg} first={newDay || !sameSender(previous, msg)} />
            </div>
        );
    });
}
