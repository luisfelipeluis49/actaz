import { type RefObject, useLayoutEffect, useState } from 'react';

import { useOwnHeight } from './useOwnHeight';

/** What a long text shows at first. `ax-folded-text` holds the same number. */
const LINES = 12;
/** A text that is only a little longer is shown whole: one more press for two lines is not worth it. */
const SLACK_LINES = 3;

/** A long text that shows its first lines until it is asked for all of them. */
export function useFoldedText(ref: RefObject<HTMLElement | null>, words: string) {
    const [long, setLong] = useState(false);
    const [all, setAll] = useState(false);
    useLayoutEffect(() => {
        const element = ref.current;
        if (!element) return;
        const line = Number.parseFloat(getComputedStyle(element).lineHeight) || 22;
        setLong(element.scrollHeight > line * (LINES + SLACK_LINES));
    }, [ref, words]);
    useOwnHeight(ref, all, { maxHeight: 'none' });
    return { long, folded: long && !all, toggle: () => setAll(!all) };
}
