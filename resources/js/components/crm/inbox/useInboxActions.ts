import { router } from '@inertiajs/react';
import { useState } from 'react';

import { inboxText as text } from '../../../i18n/crm-inbox';
import { INBOX_PATH, type InboxEntry, type MemberOption } from './types';

type Change = { action: 'atribuir' | 'status'; data: Record<string, string | number | null>; said: string };
type State = { notice: string; error: string; busy: Change['action'] | null };

const QUIET: State = { notice: '', error: '', busy: null };

/** The list again, by the filters in the address. */
const readAgain = (onFinish?: () => void) => router.reload({ only: ['entries'], onFinish });

/**
 * The server answers with the whole inbox at an address without filters, so the page asks for next to
 * nothing of that answer, keeps its own address and reads the list again.
 */
function answers(said: string, setState: (state: State) => void) {
    const refuse = (error: string) => {
        setState({ ...QUIET, error });
        readAgain();
    };
    return {
        only: ['can_manage'],
        preserveUrl: true,
        preserveScroll: true,
        preserveState: true,
        onSuccess: () => readAgain(() => setState({ ...QUIET, notice: said })),
        onError: (errors: Record<string, string>) => refuse(Object.values(errors)[0] ?? text.failed),
        onHttpException: ({ status }: { status: number }) => {
            refuse(status === 409 ? text.changed : text.failed);
            return false;
        },
        onNetworkError: () => refuse(text.failed),
    };
}

/** Giving an entry to someone and settling it. */
export function useInboxActions() {
    const [state, setState] = useState(QUIET);

    function send({ id, revision }: InboxEntry, { action, data, said }: Change) {
        if (state.busy) return;
        setState({ ...QUIET, busy: action });
        router.post(`${INBOX_PATH}/${id}/${action}`, { ...data, expected_revision: revision }, answers(said, setState));
    }

    function assign(entry: InboxEntry, member: MemberOption | null) {
        const said = text.assignedNotice(entry.contact_name, member?.name ?? null);
        send(entry, { action: 'atribuir', data: { assigned_user_id: member?.user_id ?? null }, said });
    }

    function toggle(entry: InboxEntry) {
        const status = entry.status === 'pending' ? 'handled' : 'pending';
        const said = status === 'handled' ? text.handledNotice : text.reopenedNotice;
        send(entry, { action: 'status', data: { status }, said: said(entry.contact_name) });
    }

    return { ...state, assign, toggle };
}

export type InboxActions = ReturnType<typeof useInboxActions>;
