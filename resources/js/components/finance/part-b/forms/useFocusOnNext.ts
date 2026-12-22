import { type RefObject, useEffect, useRef } from 'react';

/** On the button that takes a row off the list. */
export const NEXT_ROW = { 'data-next-row': true };

/**
 * A row that is done leaves with its button. The focus goes to the button that takes its place, so with
 * the keyboard a whole list is done row after row.
 */
export function useFocusOnNext(list: RefObject<HTMLElement | null>, rows: { id: number }[]) {
    const before = useRef(rows);
    useEffect(() => {
        const left = before.current.findIndex(({ id }) => !rows.some((row) => row.id === id));
        before.current = rows;
        if (left === -1 || document.activeElement !== document.body) return;
        const buttons = list.current?.querySelectorAll<HTMLElement>('[data-next-row]') ?? [];
        buttons[Math.min(left, buttons.length - 1)]?.focus();
    }, [list, rows]);
}
