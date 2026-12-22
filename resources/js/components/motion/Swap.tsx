import { type ReactNode, useLayoutEffect, useRef } from 'react';

import { cn } from '../ui/cn';
import { copyOf } from './copies';
import { canAnimate, FADE_IN, FADE_OUT, px, TEMPO, whenDone } from './tempo';

type SwapProps = {
    /** What the content stands for: a new value lifts the old content away and brings the new one in. */
    value: string | number | boolean | null | undefined;
    className?: string;
    children: ReactNode;
};

const HERE = { opacity: 1, transform: 'none', filter: 'none' };
const ABOVE = { opacity: 0, transform: 'translateY(-0.45em)', filter: 'blur(3px)' };
const BELOW = { opacity: 0, transform: 'translateY(0.45em)', filter: 'blur(3px)' };

/** One state's content. It leaves as a copy laid over its successor. */
function SwapItem({ children }: { children: ReactNode }) {
    const ref = useRef<HTMLSpanElement>(null);
    useLayoutEffect(() => {
        const item = ref.current;
        return () => {
            const box = item?.parentElement;
            if (!item || !box || !canAnimate()) return;
            const { copy } = copyOf(item);
            /* At the width it had: inside a narrower successor its words would wrap on their way out. */
            const asItWas = { width: px(item.offsetWidth), maxWidth: 'none' };
            Object.assign(copy.style, { position: 'absolute', left: '0', top: '0', ...asItWas });
            box.append(copy);
            const leaving = copy.animate([HERE, ABOVE], { ...FADE_OUT, duration: 170, fill: 'forwards' });
            whenDone([leaving], () => copy.remove());
        };
    }, []);
    return (
        <span ref={ref} className="inline-flex max-w-full items-center gap-[inherit]">
            {children}
        </span>
    );
}

/**
 * Text or an icon that turns into another in place: a status, a count, a button's label. The box
 * takes the new width as it goes, so what stands beside it slides instead of jumping.
 */
export function Swap({ value, className, children }: SwapProps) {
    const box = useRef<HTMLSpanElement>(null);
    const shown = useRef({ value, width: 0 });
    useLayoutEffect(() => {
        const element = box.current;
        if (!element) return;
        const { value: before, width } = shown.current;
        shown.current = { value, width: element.offsetWidth };
        const item = element.querySelector(':scope > :not([inert])');
        if (before === value || width === 0 || !item || !canAnimate()) return;
        /* At its full width from the start: the box catches up, the text is never cut on the way. */
        const whole = { maxWidth: 'none', flexShrink: 0 };
        const arriving = [BELOW, HERE].map((step) => ({ ...step, ...whole }));
        item.animate(arriving, { ...FADE_IN, delay: 40, fill: 'backwards' });
        element.animate([{ width: px(width) }, { width: px(element.offsetWidth) }], TEMPO.move);
    });
    return (
        <span ref={box} className={cn('relative inline-flex max-w-full items-center gap-[inherit]', className)}>
            <SwapItem key={String(value)}>{children}</SwapItem>
        </span>
    );
}
