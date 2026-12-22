import { type RefObject, useLayoutEffect, useRef } from 'react';

import { canAnimate, px, TEMPO } from './tempo';

type Seen = { box: DOMRect; at: number };

/** Where a group's thumb was last seen. Create it with `useRef(null)` next to the group's choice. */
export type ThumbTrail = RefObject<Seen | null>;

/** A thumb leaves one item and enters the next in the same update; anything older is another visit. */
const FRESH_MS = 250;

const shared = new Map<string, ThumbTrail>();

/** The trail of a group that is drawn again by each page, such as the tabs of a case. */
export function sharedTrail(name: string): ThumbTrail {
    const trail = shared.get(name) ?? { current: null };
    shared.set(name, trail);
    return trail;
}

function glide(thumb: HTMLElement, seen: Seen | null) {
    if (!seen || seen.box.width === 0 || performance.now() - seen.at > FRESH_MS || !canAnimate()) return;
    const from = seen.box;
    const to = thumb.getBoundingClientRect();
    if (to.width === 0) return;
    const away = `translate(${px(from.left - to.left)}, ${px(from.top - to.top)})`;
    thumb.animate(
        [
            { transform: away, width: px(from.width), height: px(from.height) },
            { transform: 'none', width: px(to.width), height: px(to.height) },
        ],
        TEMPO.move,
    );
}

/**
 * The mark of the current choice in a tab row, a segmented control or the navigation: render it
 * inside the chosen item only, and it travels from the previous one.
 */
export function Thumb({ trail, className }: { trail: ThumbTrail; className?: string }) {
    const ref = useRef<HTMLSpanElement>(null);
    useLayoutEffect(() => {
        const thumb = ref.current;
        if (!thumb) return undefined;
        glide(thumb, trail.current);
        return () => {
            trail.current = { box: thumb.getBoundingClientRect(), at: performance.now() };
        };
    }, [trail]);
    return <span ref={ref} aria-hidden="true" className={className} />;
}
