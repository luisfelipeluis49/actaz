import { useCallback, useEffect, useState } from 'react';

import type { WorkKind } from '../../../i18n/team';

export interface OpenWork {
    counts: Partial<Record<WorkKind, number>>;
    successors: { user_id: number; name: string; kinds: WorkKind[] }[];
    /** False when the administrator may not see every case, so the numbers may be too low. */
    sees_all_cases: boolean;
}

export type OpenWorkState = { work: OpenWork | null; failed: boolean; reload: () => void };

/** The open work of a member, asked for only when a dialog needs it. */
export function useOpenWork(memberId: number, wanted: boolean): OpenWorkState {
    const [work, setWork] = useState<OpenWork | null>(null);
    const [failed, setFailed] = useState(false);
    const [round, setRound] = useState(0);
    const reload = useCallback(() => setRound((n) => n + 1), []);

    useEffect(() => {
        if (!wanted) return undefined;
        const controller = new AbortController();
        setFailed(false);
        fetch(`/adm/users/${memberId}/trabalho`, {
            headers: { Accept: 'application/json' },
            credentials: 'same-origin',
            signal: controller.signal,
        })
            .then((response) => (response.ok ? (response.json() as Promise<OpenWork>) : Promise.reject(new Error())))
            .then(setWork)
            .catch(() => !controller.signal.aborted && setFailed(true));
        return () => controller.abort();
    }, [memberId, wanted, round]);

    return { work, failed, reload };
}
