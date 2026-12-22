import { type RefObject, useLayoutEffect, useRef } from 'react';

import { fold, grow, type GrowOptions } from './surface';

/**
 * For a panel that is in the document only while it is open: it grows out of its control as it
 * mounts and folds back into it as it goes. `options` is read when the panel opens.
 */
export function useSurface(ref: RefObject<HTMLElement | null>, options?: (pane: HTMLElement) => GrowOptions): void {
    const read = useRef(options);
    useLayoutEffect(() => {
        const pane = ref.current;
        if (!pane) return undefined;
        grow(pane, read.current?.(pane));
        return () => fold(pane);
    }, [ref]);
}
