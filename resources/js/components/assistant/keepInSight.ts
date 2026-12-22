import { whenDone } from '../motion/tempo';

/** Room kept between a card and the edge of the list it scrolls in. */
export const EDGE_PX = 16;

/** The list scrolls by itself in the panel; on a page the window does, under the top bar. */
function frameOf(card: Element): { scroller: Element; top: number; bottom: number } | null {
    const list = card.closest('[data-morph-scroll]');
    if (list) {
        const { top, bottom } = list.getBoundingClientRect();
        return { scroller: list, top, bottom };
    }
    const bar = document.querySelector('[data-shell="topbar"]')?.getBoundingClientRect().bottom ?? 0;
    const { scrollingElement: page } = document;
    return page && { scroller: page, top: Math.max(0, bar), bottom: window.innerHeight };
}

/**
 * Keeps in sight what the person just unfolded: the list moves exactly as fast as the room opens, and
 * stops when all of it is seen or the card has reached the top.
 */
export function keepInSight(card: HTMLElement, room: HTMLElement): void {
    const frame = frameOf(card);
    if (!frame) return;
    const { scroller, top, bottom } = frame;
    const box = card.getBoundingClientRect();
    const hidden = box.bottom - room.offsetHeight + room.scrollHeight + EDGE_PX - bottom;
    const by = Math.min(hidden, box.top - top - EDGE_PX);
    if (by <= 1) return;
    const from = scroller.scrollTop;
    const move = (share: number) => (scroller.scrollTop = from + by * share);
    const opening = room.getAnimations?.()[0];
    if (!opening) {
        move(1);
        return;
    }
    const follower = new ResizeObserver(() => move(opening.effect?.getComputedTiming().progress ?? 1));
    const stop = () => follower.disconnect();
    /* Whoever scrolls meanwhile knows better where to look. */
    scroller.addEventListener('wheel', stop, { once: true, passive: true });
    follower.observe(room);
    whenDone([opening], stop);
}
