/**
 * A screen that stays while its data changes (a filter, a saved form, a poll) turns into its new state (#391, #405):
 * its sections slide, a part that joins opens its own room, one that leaves folds away, one that takes another's
 * place grows out of it, and words fade into the new ones. Lists, surfaces and `Swap` move by themselves.
 */
import { changesIn, type Gone, isCopy, pastOf } from './changes';
import { anonymize, copyOf, hasLeft } from './copies';
import { fadeFromPage, fadeIn, reword, turnInto, turnOver } from './echo';
import { axisOf, foldAway, makeRoom } from './flow';
import { enliven } from './rows';
import { canAnimate } from './tempo';

/** Beyond this many changes the content was replaced, not edited: it turns over as a whole. */
const EDIT_LIMIT = 40;
/** A text that changes more often than this is a clock or a counter, not news. */
const NEWS_MS = 1500;

/** Controls draw their own state; pictures and copies on their way out are not content. */
const LEFT_ALONE = '[inert], [aria-hidden="true"], svg, canvas, select, textarea, [data-glass-host]';
/** What holds a layer for copies (copies.ts): it cannot fade itself without fading them too. */
const HOLDERS = 'dialog, [popover], [data-soft]';

const lastChange = new WeakMap<Element, number>();

/** Something else is moving the element. A colour in transition does not count. */
const isMoving = (element: Element) => element.getAnimations().some((running) => !('transitionProperty' in running));

const partsOf = (element: HTMLElement) =>
    Array.from(element.children).filter((child) => !isCopy(child)) as HTMLElement[];

function isNews(element: Element): boolean {
    const now = performance.now();
    const before = lastChange.get(element) ?? Number.NEGATIVE_INFINITY;
    lastChange.set(element, now);
    return now - before > NEWS_MS;
}

/** An icon counts as a part, though what it is drawn with does not. */
function isContent(part: Element, parent: Element): boolean {
    if (part.tagName === 'DIALOG' || parent.closest(LEFT_ALONE)) return false;
    return part.tagName.toLowerCase() === 'svg' || !part.matches(LEFT_ALONE);
}

function join(part: HTMLElement) {
    if (isMoving(part)) return;
    const axis = axisOf(part);
    if (axis) makeRoom(part, axis);
    else fadeIn(part);
}

/** The newcomers that stand where a part was, first one first. Parts that hide in turn share their parent instead. */
function newcomersAt({ parent, next, hidden }: Gone, joined: Set<Node>): HTMLElement[] {
    if (hidden) return partsOf(parent).filter((part) => joined.has(part));
    const found: HTMLElement[] = [];
    let node = next ? next.previousSibling : parent.lastChild;
    while (node && (joined.has(node) || isCopy(node))) {
        if (joined.has(node)) found.unshift(node as HTMLElement);
        node = node.previousSibling;
    }
    return found;
}

/** A copy of a part as it was. One that hid may have been emptied in the same change. */
function copyOfGone({ part, hidden }: Gone, past: (node: Node) => Node) {
    if (!hidden) return copyOf(part);
    const copy = past(part) as HTMLElement;
    copy.hidden = false;
    anonymize(copy);
    return { copy, restore: () => undefined };
}

/** A part that left turns into the newcomer in its place, or folds away. Returns the newcomer. */
function leave(gone: Gone, joined: Set<Node>, taken: Set<Node>, past: (node: Node) => Node): HTMLElement | undefined {
    const newcomers = newcomersAt(gone, joined);
    const { copy, restore } = copyOfGone(gone, past);
    const heir = newcomers.find((part) => !taken.has(part) && !isMoving(part));
    if (heir) {
        turnInto(heir, copy);
        return heir;
    }
    gone.parent.insertBefore(copy, newcomers.find(isMoving) ?? gone.next);
    restore();
    if (getComputedStyle(copy).display.startsWith('table')) copy.remove();
    const axis = copy.isConnected ? axisOf(copy) : null;
    if (axis) foldAway(copy, axis);
    else if (copy.isConnected) fadeFromPage(copy);
    return undefined;
}

/** The smallest part of the screen that holds all of these; a table goes as a whole. */
function groundOf(elements: HTMLElement[]): HTMLElement {
    let ground = elements[0];
    for (const element of elements) while (!ground.contains(element)) ground = ground.parentElement as HTMLElement;
    ground = ground.closest('table')?.parentElement ?? ground;
    return ground.matches(HOLDERS) ? (ground.firstElementChild as HTMLElement) : ground;
}

function settle(records: MutationRecord[]) {
    if (!canAnimate() || document.documentElement.hasAttribute('data-turning')) return;
    const changes = changesIn(records);
    const past = pastOf(records);
    const words = changes.words.filter((element) => !element.closest(LEFT_ALONE) && !isMoving(element));
    const joined = changes.joined.filter((part) => isContent(part, part.parentElement as HTMLElement));
    const gone = changes.gone.filter(({ part, parent }) => isContent(part, parent) && !hasLeft(part));
    const places = [...words, ...joined.map((part) => part.parentElement as HTMLElement), ...gone.map((g) => g.parent)];
    if (places.length === 0) return;
    if (places.length > EDIT_LIMIT) return turnOver(groundOf(places), past);
    const [arrivals, taken] = [new Set<Node>(joined), new Set<Node>()];
    for (const part of gone) {
        const heir = leave(part, arrivals, taken, past);
        if (heir) taken.add(heir);
    }
    for (const part of joined) if (!taken.has(part)) join(part);
    /* Last: by now everything else is back where it was, so the old words stand where they stood. */
    reword(words.filter(isNews), past);
}

/** The page's column of sections: wrappers with a single child are only packaging. */
function columnOf(screen: HTMLElement): HTMLElement {
    let column = screen;
    let parts = partsOf(column);
    while (parts.length === 1) {
        column = parts[0];
        parts = partsOf(column);
    }
    const body = parts.at(-1);
    return parts[0]?.tagName === 'HEADER' && body && body.childElementCount > 1 ? body : column;
}

/** Keeps a mounted screen soft. Returns how to stop. */
export function soften(screen: HTMLElement): () => void {
    if (typeof document.getAnimations !== 'function') return () => undefined;
    screen.dataset.soft = '';
    let column = columnOf(screen);
    let still = enliven(column, { framed: false });
    const watcher = new MutationObserver((records) => {
        settle(records);
        if (column.isConnected) return;
        /* The page was mounted again (saved from a dialog): its sections are other elements now. */
        still();
        column = columnOf(screen);
        still = enliven(column, { framed: false });
    });
    const content = { childList: true, characterData: true, characterDataOldValue: true };
    const turns = { attributes: true, attributeFilter: ['hidden'], attributeOldValue: true };
    watcher.observe(screen, { ...content, ...turns, subtree: true });
    return () => {
        still();
        watcher.disconnect();
    };
}
