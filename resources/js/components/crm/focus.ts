import { type MouseEvent, useEffect, useState } from 'react';

/** Focuses the first element with one of the ids that exists, is enabled and is rendered. */
export function focusFirst(ids: string[]): boolean {
    for (const id of ids) {
        const element = document.getElementById(id);
        if (!element || (element as HTMLButtonElement).disabled || element.getClientRects().length === 0) continue;
        element.focus();
        return true;
    }
    return false;
}

/**
 * Returns a setter that moves focus to the first usable id after React commits the next render, so the
 * target reflects the props an Inertia visit just delivered.
 */
export function usePendingFocus() {
    const [pending, setPending] = useState<string[] | null>(null);
    useEffect(() => {
        if (!pending) return;
        focusFirst(pending);
        setPending(null);
    }, [pending]);
    return setPending;
}

/**
 * Keeps a busy control focusable (`aria-disabled`, not `disabled`) and stops it from submitting again,
 * including implicit submission with Enter, which dispatches a click on the default button.
 */
export function busyProps(busy: boolean) {
    return {
        'aria-disabled': busy || undefined,
        onClick: (event: MouseEvent<HTMLButtonElement>) => {
            if (busy) event.preventDefault();
        },
    };
}
