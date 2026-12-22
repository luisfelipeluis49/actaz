import { useRef, useState } from 'react';

/**
 * Guards a dialog that submits: `start()` is false while a request is already on the way, and
 * `finish` (the visit's `onFinish`) frees it. The ref closes the gap before the next render.
 */
export function useSubmitOnce() {
    const sending = useRef(false);
    const [submitting, setSubmitting] = useState(false);
    const start = () => {
        if (sending.current) return false;
        sending.current = true;
        setSubmitting(true);
        return true;
    };
    const finish = () => {
        sending.current = false;
        setSubmitting(false);
    };
    return { submitting, start, finish };
}
