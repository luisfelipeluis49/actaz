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
    // The centre of a part that is higher than the window would hide its title and its first questions.
    const high = element.getBoundingClientRect().height > window.innerHeight;
    element.scrollIntoView({ block: high ? 'start' : 'center' });
    focusWhenShown(element);
}

/**
 * Inertia scrolls to the top when no element has the whole address as its id. It does so in a timer that it starts before
 * `navigate` and before `hashchange`, so a timer started there comes after it.
 */
const revealAfterInertia = () => void setTimeout(reveal);

/** Leads to the field that the address names, also when it is inside a closed `<details>`. */
export function useAnchor() {
    useEffect(() => {
        reveal();
        // Once: a later save also navigates, and it keeps the place where the person is.
        const forget = router.on('navigate', () => {
            forget();
            revealAfterInertia();
        });
        window.addEventListener('hashchange', revealAfterInertia);
        return () => {
            forget();
            window.removeEventListener('hashchange', revealAfterInertia);
        };
    }, []);
}
