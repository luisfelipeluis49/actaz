/** Joins class names, skipping falsy values. */
export function cn(...classes: (string | false | null | undefined)[]): string {
    return classes.filter(Boolean).join(' ');
}

/** Elements that can take keyboard focus, in document order. */
export const FOCUSABLE_SELECTOR = [
    'a[href]',
    'button:not([disabled])',
    'input:not([disabled]):not([type="hidden"])',
    'select:not([disabled])',
    'textarea:not([disabled])',
    '[tabindex]:not([tabindex="-1"])',
].join(',');

export function focusableIn(container: ParentNode): HTMLElement[] {
    return Array.from(container.querySelectorAll<HTMLElement>(FOCUSABLE_SELECTOR));
}

/**
 * Focuses `[data-autofocus]` (React does not render `autoFocus` as an attribute), else the first
 * focusable element, else the container itself.
 */
export function focusFirst(container: HTMLElement): void {
    const target =
        container.querySelector<HTMLElement>('[data-autofocus], [autofocus]') ?? focusableIn(container)[0] ?? container;
    target.focus();
}
