/** The parts of a surface arrive one after another, so a form builds itself in front of the user. */
import { canAnimate, FADE_IN } from './tempo';

const STEP_MS = 28;
const FIRST_MS = 70;
/** After this many parts the rest arrive together: long forms must not keep anyone waiting. */
const STAGGERED = 9;

/** A card arrives as one thing; a dialog's scrolling body is only the frame of its form. */
function isSurface(element: Element): boolean {
    if (element.hasAttribute('data-morph-scroll')) return false;
    const { backgroundColor, boxShadow } = getComputedStyle(element);
    return backgroundColor !== 'rgba(0, 0, 0, 0)' || boxShadow !== 'none';
}

/** The rows inside a part: a wrapper with a single child is only packaging. */
function rowsOf(part: Element): Element[] {
    if (part.matches('header, footer') || isSurface(part)) return [part];
    let group = part;
    while (group.childElementCount === 1 && group.children[0].childElementCount > 0 && !isSurface(group.children[0])) {
        group = group.children[0];
    }
    return group.childElementCount > 1 ? Array.from(group.children) : [part];
}

export function cascade(pane: Element): void {
    if (!canAnimate()) return;
    const content = pane.querySelector(':scope > [data-morph]') ?? pane;
    const rows = Array.from(content.children)
        .filter((part) => !part.classList.contains('ax-ghost'))
        .flatMap(rowsOf);
    rows.forEach((row, i) => {
        row.animate(
            [
                { opacity: 0, transform: 'translateY(12px)' },
                { opacity: 1, transform: 'none' },
            ],
            { ...FADE_IN, delay: FIRST_MS + Math.min(i, STAGGERED) * STEP_MS, fill: 'backwards' },
        );
    });
}
