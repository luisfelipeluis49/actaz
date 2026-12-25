import { useEffect } from 'react';

/** The element of an address such as `#nfse-ibscbs`; when that field is not on the page, the part before the hyphen. */
function target(hash: string): HTMLElement | null {
    const id = decodeURIComponent(hash.slice(1));
    if (!id) return null;
    return document.getElementById(id) ?? document.getElementById(id.split('-')[0] ?? id);
}

/** Two seconds of frames: more than the time that a `<details>` takes to open. */
const TRIES = 120;

/** A field cannot take the focus while its part is still opening. */
function focusWhenShown(element: HTMLElement, tries = TRIES) {
    element.focus({ preventScroll: true });
    if (document.activeElement === element || tries === 0) return;
    requestAnimationFrame(() => focusWhenShown(element, tries - 1));
}

function reveal() {
    const element = target(window.location.hash);
    if (!element) return;
    const closed = element.closest('details') ?? element.querySelector('details');
    if (closed) closed.open = true;
    element.scrollIntoView({ block: 'center' });
    focusWhenShown(element);
}

/** Leads to the field that the address names, also when it is inside a closed `<details>`. */
export function useAnchor() {
    useEffect(() => {
        reveal();
        window.addEventListener('hashchange', reveal);
        return () => window.removeEventListener('hashchange', reveal);
    }, []);
}
