import { useCallback, useEffect, useState } from 'react';

export type Person = { id: number; name: string };

/** Who may be chosen for one case. The server decides, and checks again when the form is saved. */
export type People = {
    eligible: Person[];
    /** They can't see the case yet, and this user may put them on its team. */
    addable: Person[];
};

export type CasePeople = { state: 'no-case' | 'loading' | 'failed' | 'ready'; people: People; retry: () => void };

/** A deadline needs someone who does the work; a hearing or an examination someone who sees the case. */
export type Purpose = 'deadline' | 'court_event';

const NOBODY: People = { eligible: [], addable: [] };

async function requestPeople(url: string, signal: AbortSignal): Promise<People> {
    const response = await fetch(url, {
        headers: { Accept: 'application/json' },
        credentials: 'same-origin',
        signal,
    });
    if (!response.ok) throw new Error(String(response.status));
    return (await response.json()) as People;
}

/** The people of a case. Those of another case are never shown while the answer is on its way. */
export function useCasePeople(caseId: string | number | null, purpose: Purpose): CasePeople {
    const url = caseId ? `/erp/juridico/prazos/responsaveis?legal_case_id=${caseId}&purpose=${purpose}` : null;
    const [answer, setAnswer] = useState<{ url: string | null; people: People | null }>({ url: null, people: null });
    const [attempt, setAttempt] = useState(0);

    useEffect(() => {
        if (url === null) return undefined;
        const controller = new AbortController();
        const settle = (people: People | null) => {
            if (!controller.signal.aborted) setAnswer({ url, people });
        };
        requestPeople(url, controller.signal).then(settle, () => settle(null));
        return () => controller.abort();
    }, [url, attempt]);

    const retry = useCallback(() => {
        setAnswer({ url: null, people: null });
        setAttempt((count) => count + 1);
    }, []);

    if (url === null) return { state: 'no-case', people: NOBODY, retry };
    if (answer.url !== url) return { state: 'loading', people: NOBODY, retry };
    return { state: answer.people ? 'ready' : 'failed', people: answer.people ?? NOBODY, retry };
}
