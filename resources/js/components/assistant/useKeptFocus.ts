import { type RefObject, useEffect } from 'react';

/** The row of a card: the control that folds it, and the one that is always there. */
export const rowOf = (card: Element | null | undefined) => card?.querySelector<HTMLElement>('[data-card-row]') ?? null;

/**
 * A focused button that goes away (approved, stopped, sent) must not drop the keyboard at the top of
 * the page: the row of its card takes the focus.
 */
export function useKeptFocus(list: RefObject<HTMLElement | null>): void {
    useEffect(() => {
        const box = list.current;
        if (!box) return undefined;
        let last: { control: Element; card: Element | null } | null = null;
        const remember = ({ target }: FocusEvent) => {
            const control = target as Element;
            last = { control, card: control.closest('[data-card]') };
        };
        const forget = ({ relatedTarget }: FocusEvent) => {
            if (relatedTarget) last = null;
        };
        const watcher = new MutationObserver(() => {
            if (!last || last.control.isConnected) return;
            const { card } = last;
            last = null;
            const lost = document.activeElement === null || document.activeElement === document.body;
            if (lost && card?.isConnected) rowOf(card)?.focus({ preventScroll: true });
        });
        box.addEventListener('focusin', remember);
        box.addEventListener('focusout', forget);
        watcher.observe(box, { childList: true, subtree: true });
        return () => {
            box.removeEventListener('focusin', remember);
            box.removeEventListener('focusout', forget);
            watcher.disconnect();
        };
    }, [list]);
}
