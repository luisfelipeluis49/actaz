import { useRef } from 'react';

import { contactSources } from '../../../i18n/crm';
import { inboxText as text } from '../../../i18n/crm-inbox';
import { Lively, type ThumbTrail } from '../../motion';
import { Badge, cn } from '../../ui';
import { shortMoment } from '../dates';
import { CrmIcon, type CrmIconName } from '../icons';
import { SplitRow, splitRow } from '../SplitView';
import type { Channel, InboxEntry } from './types';

const CHANNEL_ICONS: Record<Channel, CrmIconName> = {
    manual: 'pen',
    website_form: 'form',
    website_chatbot: 'chat',
    whatsapp: 'whatsapp',
    client_portal: 'documentos',
};

function ChannelMark({ channel, current }: { channel: Channel; current: boolean }) {
    return (
        <span
            className={cn(
                'grid size-9 place-items-center rounded-full transition-colors',
                current ? 'bg-highlight text-highlight-foreground' : 'bg-surface-subtle text-foreground-muted',
            )}
        >
            <CrmIcon name={CHANNEL_ICONS[channel] ?? 'pen'} />
        </span>
    );
}

function markOf(entry: InboxEntry) {
    if (entry.needs_human_reply) return <Badge tone="warning">{text.replies}</Badge>;
    if (entry.potential_duplicate) return <Badge tone="info">{text.duplicates}</Badge>;
    return null;
}

type InboxListProps = { entries: InboxEntry[]; currentId: number | undefined; onOpen: (entry: InboxEntry) => void };

export function InboxList({ entries, currentId, onOpen }: InboxListProps) {
    const trail: ThumbTrail = useRef(null);
    return (
        <Lively aria-label={text.list} className="relative space-y-1">
            {entries.map((entry) => {
                const current = entry.id === currentId;
                return (
                    <li key={entry.id} className="list-none">
                        <button
                            type="button"
                            id={`entry-${entry.id}`}
                            aria-current={current || undefined}
                            onClick={() => onOpen(entry)}
                            className={splitRow}
                        >
                            <SplitRow
                                current={current}
                                trail={trail}
                                lead={<ChannelMark channel={entry.channel} current={current} />}
                                title={entry.contact_name}
                                note={entry.assigned_user_name ?? contactSources[entry.channel]}
                                time={shortMoment(entry.captured_at)}
                                mark={markOf(entry)}
                            />
                        </button>
                    </li>
                );
            })}
        </Lively>
    );
}
