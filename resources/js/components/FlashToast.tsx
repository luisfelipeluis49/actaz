import { router, usePage } from '@inertiajs/react';
import { useEffect } from 'react';

import { DEFAULT_TOAST_DURATION, type ToastTone, useToast } from './ui';

/** A slow reader needs about this long for each character. */
const READING_MS = 60;

/**
 * What the server says about a save, where the person is looking: at the top of a long page nobody would see it. A
 * page whose answers are not all good news gives another `tone`.
 */
export default function FlashToast({ tone = 'success' }: { tone?: ToastTone }) {
    const page = usePage<{ status?: string | null }>();
    const { notify } = useToast();
    useEffect(() => {
        const { status } = page.props;
        if (!status) return;
        notify({ title: status, tone, duration: Math.max(DEFAULT_TOAST_DURATION, status.length * READING_MS) });
        // Said once: a partial reload and the way back keep the props of the page, and would say it again.
        router.replaceProp('status', null);
    }, [page, notify, tone]);
    return null;
}
