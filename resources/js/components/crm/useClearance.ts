import { useHttp } from '@inertiajs/react';
import { type FormEvent, useRef, useState } from 'react';

import { conflictText as text } from '../../i18n/crm';

/** Message for a failed clearance: the server's 409 message, "result changed", forbidden or generic. */
function clearanceMessage(status: number, data: string) {
    if (status === 403) return text.forbidden;
    if (status !== 409) return text.failed;
    try {
        const message: unknown = JSON.parse(data)?.message;
        return typeof message === 'string' ? message : text.resultChanged;
    } catch {
        return text.resultChanged;
    }
}

/** Clears the matches of an opportunity or of a case with a reason. `root` is the address of the one it is about. */
export function useClearance<Response>(root: string, onCleared: (response: Response) => void) {
    const form = useHttp<{ justification: string; snapshot: string }, Response>({ justification: '', snapshot: '' });
    const [error, setError] = useState('');
    const field = useRef<HTMLTextAreaElement>(null);
    /** `snapshot`: the report the person has just read. The server refuses the clearance if it changed. */
    const start = (snapshot: string) => {
        form.clearErrors();
        form.setData({ justification: '', snapshot });
        setError('');
    };
    const submit = (event: FormEvent<HTMLFormElement>, close: () => void) => {
        event.preventDefault();
        if (form.processing) return;
        setError('');
        const onSuccess = (response: Response) => {
            close();
            onCleared(response);
        };
        const options = {
            onSuccess,
            onError: () => field.current?.focus(),
            onHttpException: ({ status, data }: { status: number; data: string }) =>
                setError(clearanceMessage(status, data)),
            onNetworkError: () => setError(text.failed),
        };
        void form.post(`${root}/liberacoes-de-conflito`, options).catch(() => {});
    };
    return { form, error, field, start, submit };
}

export type ClearanceModel = Pick<ReturnType<typeof useClearance>, 'form' | 'error' | 'field' | 'start' | 'submit'>;
