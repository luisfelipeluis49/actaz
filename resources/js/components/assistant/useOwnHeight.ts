import { type RefObject, useLayoutEffect, useRef } from 'react';

import { canAnimate, TEMPO } from '../motion';
import { px } from '../motion/tempo';

type Shown = { whole: boolean; height: number; running: Animation | null };

/**
 * A text that shows more or fewer of its lines goes from one height to the other in place. `held` is
 * what it looks like on the way: whole, so its last lines are covered and uncovered, never cut out.
 */
export function useOwnHeight(ref: RefObject<HTMLElement | null>, whole: boolean, held: Keyframe): void {
    const shown = useRef<Shown>({ whole, height: 0, running: null });
    /* Measured at every change: the text may have been folded, or have grown, since the last one. */
    useLayoutEffect(() => {
        const element = ref.current;
        if (!element) return;
        const last = shown.current;
        if (last.whole === whole) {
            if (last.running?.playState !== 'running') last.height = element.offsetHeight;
            return;
        }
        const before = last.running?.playState === 'running' ? element.offsetHeight : last.height;
        last.running?.cancel();
        const after = element.offsetHeight;
        shown.current = { whole, height: after, running: null };
        if (before === 0 || before === after || !canAnimate()) return;
        const steps = [before, after].map((height) => ({ height: px(height), ...held }));
        shown.current.running = element.animate(steps, whole ? TEMPO.move : TEMPO.fold);
    });
}
