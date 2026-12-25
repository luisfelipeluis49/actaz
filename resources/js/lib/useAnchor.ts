import { router } from '@inertiajs/react';
import { useEffect } from 'react';

/**
 * The field of an address such as `#nfse-ibscbs` or `#perfil/rbt12_override_brl`; when it is not on the page for this
 * person, the part of the page before the hyphen or the slash.
 */
function target(hash: string): HTMLElement | null {
    const place = decodeURIComponent(hash.slice(1));
    if (!place) return null;
    const field = place.split('/').at(-1) ?? place;
    return document.getElementById(field) ?? document.getElementById(place.split(/[-/]/)[0]);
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

/**
 * Leads to the field that the address names, also when it is inside a closed `<details>`. When no element has the whole
 * address as its id, Inertia scrolls to the top once the page is there, in a timer that it starts before `navigate`. So
 * this looks again after that timer, once: a later save keeps the place where the person is.
 */
export function useAnchor() {
    useEffect(() => {
        reveal();
        const forget = router.on('navigate', () => {
            forget();
            setTimeout(reveal);
        });
        window.addEventListener('hashchange', reveal);
        return () => {
            forget();
            window.removeEventListener('hashchange', reveal);
        };
    }, []);
}
