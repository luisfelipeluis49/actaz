import { useRef, useState } from 'react';

/**
 * Sends one request at a time, asking first when there is a question. A second press while the
 * question is open or the request is in flight does nothing. `send` calls `done` from `onFinish`.
 */
export function useSingleFlight() {
    const busy = useRef(false);
    const [sending, setSending] = useState(false);
    const done = () => {
        busy.current = false;
        setSending(false);
    };
    const run = async (send: (done: () => void) => void, ask?: () => Promise<boolean>) => {
        if (busy.current) return;
        busy.current = true;
        if (ask && !(await ask())) {
            busy.current = false;
            return;
        }
        setSending(true);
        send(done);
    };
    return { run, sending };
}
