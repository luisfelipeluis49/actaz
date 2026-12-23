import { collectionText } from '../../../../i18n/finance-collection';
import { Badge, type BadgeTone } from '../../../ui';
import type { Reminder } from '../titles-types';
import { dayLabel } from './reminder-days';

type ReasonKey = keyof typeof collectionText.reminderReason;

function deliveryBadge(status: string): { label: string; tone: BadgeTone } {
    if (status === 'enviado') return { label: collectionText.reminderStateSent, tone: 'success' };
    if (status === 'nao_confirmado') return { label: collectionText.reminderStateUnconfirmed, tone: 'warning' };
    if (status === 'nao_enviado') return { label: collectionText.reminderStateNotSent, tone: 'neutral' };
    return { label: collectionText.reminderStateScheduled, tone: 'info' };
}

function channelLabel(channel: string): string {
    if (channel === 'whatsapp') return collectionText.reminderChannelWhatsapp;
    return collectionText.reminderChannelEmail;
}

function reasonLabel(code: string | null): string | null {
    if (!code) return null;
    if (code in collectionText.reminderReason) {
        return collectionText.reminderReason[code as ReasonKey];
    }
    return code;
}

function ReminderLine({ reminder }: { reminder: Reminder }) {
    const { label, tone } = deliveryBadge(reminder.delivery_status);
    const reason = reasonLabel(reminder.failure_reason);
    return (
        <li className="flex min-h-9 flex-wrap items-center gap-x-3 gap-y-1 py-1.5 text-sm">
            <span className="w-28 font-medium">{dayLabel(reminder.offset_days)}</span>
            <span className="w-20 text-xs text-foreground-muted">{channelLabel(reminder.channel)}</span>
            <Badge tone={tone}>{label}</Badge>
            {reason && <span className="flex-1 text-xs text-foreground-muted">{reason}</span>}
        </li>
    );
}

/** Lists each reminder of a receivable with its delivery state and reason; never renders addresses or phones. */
export function ReminderStatusList({ reminders }: { reminders: Reminder[] }) {
    return (
        <div>
            <p className="text-xs font-medium text-foreground-muted">{collectionText.reminderStatusHeading}</p>
            {reminders.length === 0 ? (
                <p className="mt-1 text-xs text-foreground-muted">{collectionText.reminderEmpty}</p>
            ) : (
                <ul className="mt-1 divide-y divide-border">
                    {reminders.map((reminder) => (
                        <ReminderLine key={reminder.id} reminder={reminder} />
                    ))}
                </ul>
            )}
        </div>
    );
}
