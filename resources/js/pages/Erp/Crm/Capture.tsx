import { Head, router } from '@inertiajs/react';
import { useEffect, useState } from 'react';

import { CrmIcon } from '../../../components/crm/icons';
import { InboxEntryPane } from '../../../components/crm/inbox/InboxEntryPane';
import { InboxFilterBar, useInboxFilters } from '../../../components/crm/inbox/InboxFilterBar';
import { InboxList } from '../../../components/crm/inbox/InboxList';
import {
    INBOX_LIMIT,
    type InboxEntry,
    type InboxFilterValues,
    type MemberOption,
    statusOf,
} from '../../../components/crm/inbox/types';
import { useInboxActions } from '../../../components/crm/inbox/useInboxActions';
import { SplitView } from '../../../components/crm/SplitView';
import { EmptyState, Notice } from '../../../components/ui';
import { inboxText as text } from '../../../i18n/crm-inbox';
import ErpLayout from '../../../layouts/ErpLayout';

interface Props {
    firm: { id: number; name: string };
    entries: InboxEntry[];
    members: MemberOption[];
    can_manage: boolean;
    filters: InboxFilterValues;
}

/** What is open: the chosen entry or, once it has left the list, the one that took its place. */
function useOpenEntry(rows: InboxEntry[]) {
    const [chosen, setChosen] = useState({ id: rows[0]?.id, at: 0 });
    const current = rows.find(({ id }) => id === chosen.id) ?? rows[Math.min(chosen.at, rows.length - 1)];
    const open = (entry: InboxEntry) => setChosen({ id: entry.id, at: rows.indexOf(entry) });
    return { current, open };
}

/**
 * The address without a status brings both kinds. When handled entries may have pushed pending ones
 * past the server's limit, the pending list is asked for by name.
 */
function useWholePendingList({ entries, filters }: Pick<Props, 'entries' | 'filters'>) {
    const cut = filters.status === null && entries.length >= INBOX_LIMIT;
    useEffect(() => {
        if (cut) router.reload({ data: { status: 'pending' }, only: ['entries', 'filters'] });
    }, [cut]);
}

function Empty({ filtered, handled }: { filtered: boolean; handled: boolean }) {
    if (filtered) return <EmptyState title={text.noMatch}>{text.noMatchHint}</EmptyState>;
    return (
        <EmptyState icon={<CrmIcon name="tray" className="size-5" />} title={handled ? text.noneHandled : text.none}>
            {text.noneHint}
        </EmptyState>
    );
}

function Inbox({ rows, members, can_manage }: { rows: InboxEntry[] } & Pick<Props, 'members' | 'can_manage'>) {
    const { current, open } = useOpenEntry(rows);
    const actions = useInboxActions();
    return (
        <>
            {actions.error && (
                <Notice tone="danger" role="alert">
                    {actions.error}
                </Notice>
            )}
            {current && (
                <SplitView list={<InboxList entries={rows} currentId={current.id} onOpen={open} />}>
                    <InboxEntryPane entry={current} members={members} canManage={can_manage} actions={actions} />
                </SplitView>
            )}
            <p role="status" className="sr-only">
                {actions.notice}
            </p>
        </>
    );
}

export default function CrmCapture({ firm, entries, members, can_manage, filters }: Props) {
    const status = statusOf(filters);
    const state = useInboxFilters(filters);
    const rows = entries.filter((entry) => entry.status === status);
    const atLimit = entries.length >= INBOX_LIMIT;
    const replies = rows.filter((entry) => entry.needs_human_reply).length;
    const summary =
        status === 'handled' ? text.handled(rows.length, atLimit) : text.pending(rows.length, replies, atLimit);
    useWholePendingList({ entries, filters });
    return (
        <ErpLayout firmName={firm.name} title={text.title} description={<p>{summary}</p>}>
            <Head title={text.title} />
            <div className="space-y-4">
                <InboxFilterBar filters={state} status={status} members={members} />
                {rows.length === 0 && <Empty filtered={state.active} handled={status === 'handled'} />}
                <Inbox key={status} rows={rows} members={members} can_manage={can_manage} />
            </div>
        </ErpLayout>
    );
}
