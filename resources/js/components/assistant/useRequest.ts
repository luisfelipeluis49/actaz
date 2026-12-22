import { useCallback, useState } from 'react';

import type { Outcome } from './desk';

/** One request of a card at a time: which one is on its way, and the words of a refusal. */
export function useRequest<Name extends string>() {
    const [busy, setBusy] = useState<Name | null>(null);
    const [error, setError] = useState<string | null>(null);
    const start = useCallback(async (name: Name, request: () => Promise<Outcome>) => {
        setBusy(name);
        setError(null);
        const outcome = await request();
        setBusy(null);
        if (!outcome.ok) setError(outcome.message);
        return outcome;
    }, []);
    return { busy, error, setError, start };
}

/** What the footer of a card can ask the server for. */
export type CardRequest = ReturnType<typeof useRequest<'approve' | 'cancel' | 'stop' | 'retry'>>;
