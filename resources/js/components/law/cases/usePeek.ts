import { type KeyboardEvent, type RefObject, useRef, useState } from 'react';

import { canAnimate } from '@/components/motion';

const STEPS: Record<string, number> = { ArrowUp: -1, ArrowDown: 1 };

const peekButton = (list: RefObject<HTMLElement | null>, id: number | null) =>
    list.current?.querySelector<HTMLElement>(`[data-peek="${id}"]`);

/**
 * Which row the panel at the side of a list shows. A row opens it, the up and down keys walk the
 * list while it is open, and Escape closes it and gives the focus back to the row on show.
 */
export function usePeek<Row extends { id: number }>(rows: Row[]) {
    const list = useRef<HTMLDivElement>(null);
    const [id, setId] = useState<number | null>(null);
    const index = rows.findIndex((row) => row.id === id);
    /* A filter or another page took the row away: the panel goes with it, and must not come back by itself. */
    if (id !== null && index < 0) setId(null);

    const close = () => {
        setId(null);
        peekButton(list, id)?.focus({ preventScroll: true });
    };
    const walk = (step: number) => {
        const next = rows[index + step];
        if (!next) return;
        const button = peekButton(list, next.id);
        setId(next.id);
        if (button?.closest('table')?.contains(document.activeElement)) button.focus({ preventScroll: true });
        button?.closest('tr')?.scrollIntoView?.({ block: 'nearest', behavior: canAnimate() ? 'smooth' : 'auto' });
    };
    const onKeyDown = (event: KeyboardEvent) => {
        const modified = event.altKey || event.ctrlKey || event.metaKey || event.shiftKey;
        if (index < 0 || event.defaultPrevented || modified) return;
        if (event.key !== 'Escape' && !STEPS[event.key]) return;
        event.preventDefault();
        if (event.key === 'Escape') close();
        else walk(STEPS[event.key]);
    };
    return { list, shown: rows[index] ?? null, show: setId, close, onKeyDown };
}
