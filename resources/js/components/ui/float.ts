import { type RefObject, useLayoutEffect } from 'react';

const GAP = 8;

type Size = { width: number; height: number };

const within = (value: number, room: number) => Math.max(GAP, Math.min(value, room - GAP));

/** Under the anchor, or above it when only that side has room; never past the edges of the window. */
function place(panel: HTMLElement, { width, height }: Size, anchor: HTMLElement) {
    const { clientWidth, clientHeight } = document.documentElement;
    const at = anchor.getBoundingClientRect();
    const above = at.top - GAP - height;
    const fits = at.bottom + GAP + height <= clientHeight - GAP;
    const top = fits || above < GAP ? at.bottom + GAP : above;
    Object.assign(panel.style, {
        position: 'fixed',
        inset: 'auto',
        margin: '0',
        left: `${within(at.left, clientWidth - width)}px`,
        top: `${within(top, clientHeight - height)}px`,
    });
}

/**
 * Lifts a panel over dialogs and scrolling boxes, which would cut it, and keeps it at its parent.
 * A browser without `popover` leaves the panel where its classes put it.
 */
export function useFloat(ref: RefObject<HTMLElement | null>, active: boolean): void {
    useLayoutEffect(() => {
        const panel = ref.current;
        const anchor = panel?.parentElement;
        if (!active || !anchor || !panel.showPopover) return undefined;
        panel.popover = 'manual';
        panel.showPopover();
        // Its own size, read before it grows out of the control: a scroll meanwhile would measure a smaller one.
        const size = { width: panel.offsetWidth, height: panel.offsetHeight };
        const follow = () => place(panel, size, anchor);
        follow();
        window.addEventListener('scroll', follow, true);
        window.addEventListener('resize', follow);
        return () => {
            window.removeEventListener('scroll', follow, true);
            window.removeEventListener('resize', follow);
        };
    }, [ref, active]);
}
