import { type CSSProperties, type RefObject, useLayoutEffect, useRef } from 'react';

import { canAnimate, TEMPO } from '../motion';
import { px } from '../motion/tempo';

/**
 * Keeps the end of a line free for what stands there. That room opens and closes with the line in
 * place, except when `state` changes with it: then the line is another one from the first moment.
 */
export function useEndRoom(ref: RefObject<HTMLElement | null>, size: number, state?: unknown): CSSProperties {
    const shown = useRef({ size, state });
    useLayoutEffect(() => {
        const before = shown.current;
        shown.current = { size, state };
        if (before.size === size || before.state !== state || !canAnimate()) return;
        ref.current?.animate([{ marginRight: px(before.size) }, { marginRight: px(size) }], TEMPO.move);
    }, [ref, size, state]);
    return { marginRight: px(size) };
}
