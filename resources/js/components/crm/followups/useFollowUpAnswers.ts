import { useState } from 'react';

import { usePendingFocus } from '../focus';
import { firstActionId } from './FollowUpActions';
import { type FollowUp, isOpen } from './types';

/**
 * What the server answered about a follow-up: said aloud, and the focus on the next one that is still
 * open (or on `lastResort`, the id of what stays when the list is empty).
 */
export function useFollowUpAnswers(rows: FollowUp[], lastResort: string) {
    const [notice, setNotice] = useState('');
    const [error, setError] = useState('');
    const focusAfterRender = usePendingFocus();
    const ended = (followUp: FollowUp) => (message: string) => {
        setError('');
        setNotice(message);
        const at = rows.findIndex(({ id }) => id === followUp.id);
        const next = [...rows.slice(at + 1), ...rows.slice(0, at).reverse()].filter(
            (row) => isOpen(row) && row.can_handle,
        );
        focusAfterRender([...next.map(({ id }) => firstActionId(id)), lastResort]);
    };
    return { notice, error, refused: setError, ended };
}

export type FollowUpAnswers = ReturnType<typeof useFollowUpAnswers>;
