import { type RefObject, useLayoutEffect } from 'react';

/** Distance from the top of the page, whatever movement the element is in. */
function topOf(element: HTMLElement): number {
    let top = 0;
    let at: HTMLElement | null = element;
    while (at) {
        top += at.offsetTop;
        at = at.offsetParent as HTMLElement | null;
    }
    return top;
}

/** The space ErpLayout leaves under a page is halved: these screens end close to the window's edge. */
export const FILL_HEIGHT = '-mb-6 h-[max(26rem,calc(100dvh-var(--fill-top,17rem)-1.5rem))]';

/**
 * Gives an element what is left of the window under it, so its parts scroll and the page does not:
 * a board, a conversation. Use it with `FILL_HEIGHT`. It follows what stands above (a notice, filters
 * in two lines).
 */
export function useFillHeight(ref: RefObject<HTMLElement | null>): void {
    useLayoutEffect(() => {
        const element = ref.current;
        const column = element?.parentElement;
        if (!element || !column) return undefined;
        const fit = () => element.style.setProperty('--fill-top', `${topOf(element)}px`);
        fit();
        if (typeof ResizeObserver === 'undefined') return undefined;
        const observer = new ResizeObserver(fit);
        observer.observe(column);
        observer.observe(document.body);
        return () => observer.disconnect();
    }, [ref]);
}
