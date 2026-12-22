/**
 * A screen that stays while its data changes (a filter, a saved form, a poll) never blinks (#391):
 * its sections slide, parts that join the page open their own room, and words that change fade into
 * the new ones. Lists, surfaces and `Swap` move by themselves and are left alone.
 */
import { makeRoom } from './flow';
import { enliven } from './rows';
import { canAnimate, FADE_IN } from './tempo';

/** Beyond this many changes the screen was replaced, not edited: one calm fade for all of it. */
const EDIT_LIMIT = 40;
/** A text that changes more often than this is a clock or a counter, not news. */
const NEWS_MS = 1500;

/** Controls draw their own state; pictures and copies on their way out are not content. */
const LEFT_ALONE = '[inert], [aria-hidden="true"], svg, canvas, select, textarea, [data-glass-host]';
const FLOWS = ['block', 'flex', 'grid', 'flow-root', 'list-item'];

const lastChange = new WeakMap<Element, number>();

const isMoving = (element: Element) => element.getAnimations().length > 0;

function fade(element: Element) {
    element.animate([{ opacity: 0 }, { opacity: 1 }], FADE_IN);
}

function isNews(element: Element): boolean {
    const now = performance.now();
    const before = lastChange.get(element) ?? Number.NEGATIVE_INFINITY;
    lastChange.set(element, now);
    return now - before > NEWS_MS;
}

/** Whether the element is a row of a column, so its room can open between its neighbours. */
function isStacked(element: HTMLElement): boolean {
    const { display, position } = getComputedStyle(element);
    if (!FLOWS.includes(display) || position === 'absolute' || position === 'fixed') return false;
    const parent = getComputedStyle(element.parentElement as HTMLElement);
    return parent.display === 'flex' ? parent.flexDirection.startsWith('column') : parent.display === 'block';
}

function join(part: HTMLElement) {
    const parent = part.parentElement;
    if (!parent || part.tagName === 'DIALOG' || parent.hasAttribute('data-lively')) return;
    if (part.closest(LEFT_ALONE) || isMoving(part)) return;
    /* A dialog follows the height of what it holds; opening room inside it would move it twice. */
    if (isStacked(part) && !part.closest('[data-morph]')) makeRoom(part);
    else fade(part);
}

/** The elements whose words changed, and the parts that joined the page. */
function changesIn(records: MutationRecord[]) {
    const words = new Set<Element>();
    const parts = new Set<HTMLElement>();
    for (const { type, target, addedNodes } of records) {
        if (type === 'characterData' && target.parentElement) words.add(target.parentElement);
        for (const node of addedNodes) {
            if (node.nodeType === Node.ELEMENT_NODE) parts.add(node as HTMLElement);
            else if (node.nodeType === Node.TEXT_NODE) words.add(target as Element);
        }
    }
    return { words, parts };
}

function settle(screen: HTMLElement, records: MutationRecord[]) {
    if (!canAnimate() || document.documentElement.hasAttribute('data-turning')) return;
    const { words, parts } = changesIn(records);
    if (words.size + parts.size > EDIT_LIMIT) return fade(screen);
    for (const part of parts) if (part.isConnected) join(part);
    for (const element of words) {
        if (!element.isConnected || element.closest(LEFT_ALONE) || !isNews(element) || isMoving(element)) continue;
        fade(element);
    }
}

/** The page's column of sections: wrappers with a single child are only packaging. */
function columnOf(screen: HTMLElement): HTMLElement {
    let column = screen;
    while (column.childElementCount === 1) column = column.firstElementChild as HTMLElement;
    const body = column.lastElementChild as HTMLElement | null;
    return column.firstElementChild?.tagName === 'HEADER' && body && body.childElementCount > 1 ? body : column;
}

/** Keeps a mounted screen soft. Returns how to stop. */
export function soften(screen: HTMLElement): () => void {
    if (typeof document.getAnimations !== 'function') return () => undefined;
    const still = enliven(columnOf(screen));
    const watcher = new MutationObserver((records) => settle(screen, records));
    watcher.observe(screen, { childList: true, characterData: true, subtree: true });
    return () => {
        still();
        watcher.disconnect();
    };
}
