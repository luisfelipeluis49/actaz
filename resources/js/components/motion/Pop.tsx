import { type ReactNode, useLayoutEffect, useRef } from 'react';

import { cn } from '../ui/cn';
import { copyOf } from './copies';
import { canAnimate, FADE_OUT, px, TEMPO, whenDone } from './tempo';

const SMALL = { opacity: 0, transform: 'scale(0.4)' };
const FULL = { opacity: 1, transform: 'none' };

/** Leaves a copy exactly where the element is, which shrinks away. */
function shrinkAway(element: HTMLElement) {
    if (!canAnimate() || element.offsetWidth === 0) return;
    const { copy } = copyOf(element);
    Object.assign(copy.style, {
        position: 'absolute',
        left: px(element.offsetLeft),
        top: px(element.offsetTop),
        margin: '0',
    });
    element.before(copy);
    whenDone([copy.animate([FULL, SMALL], { ...FADE_OUT, duration: 160, fill: 'forwards' })], () => copy.remove());
}

/**
 * A small thing laid over the interface that comes and goes: a counter on a bell, a status dot, a
 * chip. `{count > 0 && <Pop>…</Pop>}`. For things in the flow of the page use `Reveal`.
 */
export function Pop({ className, children }: { className?: string; children: ReactNode }) {
    const ref = useRef<HTMLSpanElement>(null);
    useLayoutEffect(() => {
        const element = ref.current;
        if (!element) return undefined;
        if (canAnimate()) element.animate([SMALL, FULL], TEMPO.surface);
        return () => shrinkAway(element);
    }, []);
    return (
        <span ref={ref} className={cn('inline-flex', className)}>
            {children}
        </span>
    );
}
