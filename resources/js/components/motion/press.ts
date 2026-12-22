/** Remembers the control the user just pressed: what opens next grows out of it. */

const CONTROL = [
    'button',
    'a[href]',
    'summary',
    'label',
    '[role="button"]',
    '[role="menuitem"]',
    '[role="option"]',
    '[role="tab"]',
    '[data-morph-origin]',
].join(',');

/** How long after a press a surface may still grow out of its control (it may load first). */
const FRESH_MS = 1500;

/** The control and where it was: it may be gone by the time the surface opens. */
export type Press = {
    control: HTMLElement;
    box: DOMRect;
    /** For an item of a menu, the button of that menu: it is still there when the surface folds. */
    home: HTMLElement | null;
};

let last: (Press & { at: number }) | null = null;

export function pressOn(control: HTMLElement): Press {
    const menu = control.closest<HTMLElement>('[data-home]');
    const home = menu ? document.getElementById(menu.dataset.home ?? '') : null;
    return { control, box: control.getBoundingClientRect(), home };
}

/** A keyboard activation is a click too, so Enter and Space count as presses. */
function remember(event: Event) {
    const target = event.target as Partial<Element> | null;
    const control = target?.closest?.(CONTROL) as HTMLElement | null | undefined;
    if (control) last = { ...pressOn(control), at: event.timeStamp };
}

if (typeof document !== 'undefined') {
    document.addEventListener('click', remember, { capture: true, passive: true });
}

export function recentPress(): Press | null {
    if (!last || performance.now() - last.at > FRESH_MS) return null;
    return last.control.isConnected ? pressOn(last.control) : last;
}
