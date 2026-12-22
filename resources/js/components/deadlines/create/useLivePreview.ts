import { useEffect, useState } from 'react';

import { type CalculationPreview, PREVIEW_FAILED, requestPreview } from '../useCalculationPreview';

const TYPING_PAUSE_MS = 300;
const NOTHING_YET: CalculationPreview = { ready: false };

export type LivePreview = {
    preview: CalculationPreview;
    /** The result in `preview` answers what the form said before, not what it says now. */
    busy: boolean;
};

/**
 * The calculation for the form as it stands; `null` while something it needs is missing. The last
 * result stays while the next one is on its way, but it is marked: an old fatal date must never
 * pass for the current one, also when the network fails.
 */
export function useLivePreview(url: string | null): LivePreview {
    const [answer, setAnswer] = useState({ url, preview: NOTHING_YET });

    useEffect(() => {
        if (url === null) {
            setAnswer({ url, preview: NOTHING_YET });
            return undefined;
        }
        const controller = new AbortController();
        const settle = (preview: CalculationPreview) => {
            if (!controller.signal.aborted) setAnswer({ url, preview });
        };
        const timer = window.setTimeout(() => {
            requestPreview(url, controller.signal).then(settle, () => settle(PREVIEW_FAILED));
        }, TYPING_PAUSE_MS);
        return () => {
            window.clearTimeout(timer);
            controller.abort();
        };
    }, [url]);

    if (url === null) return { preview: NOTHING_YET, busy: false };
    return { preview: answer.preview, busy: answer.url !== url };
}
