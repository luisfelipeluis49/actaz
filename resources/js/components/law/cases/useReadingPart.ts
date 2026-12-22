import { useCallback, useEffect, useRef, useState } from 'react';

import { canAnimate } from '@/components/motion';

/** Under the top bar and the row of parts, where the first line of the page can be read. */
const TOP = 160;
/** What a person does to move through the page on their own. */
const GESTURES = ['wheel', 'touchmove', 'keydown', 'pointerdown'] as const;

/**
 * The height the eye reads at: under the bars at the top of the page, at the bottom of the window
 * at its end. A fixed height would never reach the short parts a page ends with.
 */
function readingLine(): number {
    const { scrollHeight, clientHeight } = document.documentElement;
    const room = scrollHeight - clientHeight;
    const done = room > 0 ? Math.min(1, Math.max(0, window.scrollY / room)) : 0;
    return TOP + done * (clientHeight - TOP);
}

/** The last part that starts above the reading line. */
function partAt(line: number, ids: string[]): string {
    const started = ids.filter((id) => (document.getElementById(id)?.getBoundingClientRect().top ?? Infinity) <= line);
    return started.at(-1) ?? ids[0];
}

/** Moves the reader, and the focus with them, to a part of the page. */
function show(id: string) {
    const part = document.getElementById(id);
    if (!part) return;
    part.scrollIntoView({ behavior: canAnimate() ? 'smooth' : 'auto', block: 'start' });
    const heading = part.querySelector<HTMLElement>('h2');
    if (!heading) return;
    heading.tabIndex = -1;
    heading.focus({ preventScroll: true });
}

/**
 * Which part of a long page is being read, and how to go to another. A part that was asked for stays
 * marked until the person scrolls on: a short one near the end never gets to the top of the window.
 */
export function useReadingPart(ids: string[]): [current: string, go: (id: string) => void] {
    const [current, setCurrent] = useState(ids[0]);
    const asked = useRef(false);
    const key = ids.join(' ');
    useEffect(() => {
        const parts = key.split(' ');
        let frame = 0;
        const read = () => {
            frame = 0;
            if (!asked.current) setCurrent(partAt(readingLine(), parts));
        };
        const onScroll = () => {
            if (frame === 0) frame = requestAnimationFrame(read);
        };
        const onGesture = () => {
            asked.current = false;
        };
        document.addEventListener('scroll', onScroll, { passive: true });
        for (const name of GESTURES) document.addEventListener(name, onGesture, { capture: true, passive: true });
        return () => {
            cancelAnimationFrame(frame);
            document.removeEventListener('scroll', onScroll);
            for (const name of GESTURES) document.removeEventListener(name, onGesture, { capture: true });
        };
    }, [key]);
    const go = useCallback((id: string) => {
        asked.current = true;
        setCurrent(id);
        show(id);
    }, []);
    return [current, go];
}
