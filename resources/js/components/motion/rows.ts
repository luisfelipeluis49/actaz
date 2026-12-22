/**
 * Lists whose rows arrive, leave and change places in front of the user (#391). It watches the DOM,
 * so any list or table body can use it and React keeps rendering plain children.
 */
import { type RefObject, useEffect } from 'react';

import { copyOf, exitLayer, hasLeft } from './copies';
import { canAnimate, FADE_IN, FADE_OUT, px, TEMPO, whenDone } from './tempo';

type Place = { left: number; top: number; width: number; height: number; cells: number[] };

/** Rows that arrive together come in one after another, up to this many. */
const STAGGERED = 8;
const STEP_MS = 24;
/** Beyond this many changes the list was replaced, not edited: a calm cross-fade reads better. */
const EDIT_LIMIT = 12;

/**
 * Layout position inside the list, whatever scrolls. Measured from the list itself: what `offsetTop` counts from is
 * another element while the page around the list is still moving into place.
 */
function placeOf(row: HTMLElement, list: HTMLElement): Place {
    const within = row.offsetParent === list;
    const [left, top] = within ? [list.clientLeft, list.clientTop] : [-list.offsetLeft, -list.offsetTop];
    const cells = row.tagName === 'TR' ? Array.from(row.children, (cell) => (cell as HTMLElement).offsetWidth) : [];
    return {
        left: row.offsetLeft + left,
        top: row.offsetTop + top,
        width: row.offsetWidth,
        height: row.offsetHeight,
        cells,
    };
}

const isRow = (node: Node): node is HTMLElement => node.nodeType === 1 && !(node as Element).hasAttribute('inert');

/** How far a row is from its layout position right now, when a movement is interrupted. */
function drift(row: HTMLElement) {
    const { transform } = getComputedStyle(row);
    const matrix = !transform || transform === 'none' ? null : new DOMMatrix(transform);
    return { x: matrix?.m41 ?? 0, y: matrix?.m42 ?? 0 };
}

function travel(row: HTMLElement, from: Place, to: Place) {
    const { x, y } = drift(row);
    const [dx, dy] = [from.left - to.left + x, from.top - to.top + y];
    if (Math.abs(dx) < 1 && Math.abs(dy) < 1) return;
    row.animate([{ transform: `translate(${px(dx)}, ${px(dy)})` }, { transform: 'none' }], TEMPO.move);
}

/** A row that opens its own room (`Reveal`, `Unfold`) is already on its way. */
function arrive(row: HTMLElement, order: number, calm: boolean) {
    if (row.getAnimations().length > 0) return;
    const from = calm ? { opacity: 0 } : { opacity: 0, transform: 'translateY(-10px) scale(0.985)' };
    const delay = calm ? 0 : Math.min(order, STAGGERED) * STEP_MS;
    row.animate([from, { opacity: 1, transform: 'none' }], { ...FADE_IN, delay, fill: 'backwards' });
}

/** A table row only keeps its columns inside a table. */
function housed(copy: HTMLElement, { cells, width }: Place): HTMLElement {
    if (copy.tagName !== 'TR') return copy;
    Array.from(copy.children).forEach((cell, i) => ((cell as HTMLElement).style.width = px(cells[i] ?? 0)));
    const table = document.createElement('table');
    table.style.cssText = `width:${px(width)};table-layout:fixed;border-collapse:collapse;font-size:inherit`;
    const body = document.createElement('tbody');
    body.append(copy);
    table.append(body);
    return table;
}

/** Where the rows' layout positions start from, on screen. */
function originOf(list: HTMLElement) {
    const { left, top } = list.getBoundingClientRect();
    return { left: left - list.scrollLeft, top: top - list.scrollTop };
}

function leave(row: HTMLElement, place: Place, list: HTMLElement, layer: HTMLElement): Animation {
    const origin = originOf(list);
    const box = housed(copyOf(row).copy, place);
    box.className += ` ${list.closest('table')?.className ?? ''}`;
    Object.assign(box.style, {
        position: 'fixed',
        left: px(origin.left + place.left),
        top: px(origin.top + place.top),
        width: px(place.width),
        margin: '0',
    });
    layer.append(box);
    const away = { opacity: 0, transform: 'translateX(10px) scale(0.985)' };
    return box.animate([{ opacity: 1, transform: 'none' }, away], { ...FADE_OUT, duration: 200, fill: 'forwards' });
}

/** The page is in the middle of a page transition, which already moves everything in it. */
const inTransition = () => document.documentElement.hasAttribute('data-turning');

function animateChanges(list: HTMLElement, before: Map<HTMLElement, Place>, after: Map<HTMLElement, Place>) {
    const added = [...after.keys()].filter((row) => !before.has(row));
    const removed = [...before.keys()].filter((row) => !after.has(row) && !hasLeft(row));
    const calm = added.length + removed.length > EDIT_LIMIT;
    added.forEach((row, i) => arrive(row, i, calm));
    for (const [row, place] of after) {
        const old = before.get(row);
        if (old) travel(row, old, place);
    }
    if (calm || removed.length === 0) return;
    const layer = exitLayer();
    const leaving = removed.map((row) => leave(row, before.get(row) as Place, list, layer));
    whenDone(leaving, () => layer.remove());
}

/** Makes the rows of a list move. Returns how to stop. */
export function enliven(list: HTMLElement): () => void {
    const measure = () =>
        new Map((Array.from(list.children).filter(isRow) as HTMLElement[]).map((r) => [r, placeOf(r, list)]));
    let places = measure();
    const rows = new MutationObserver(() => {
        const next = measure();
        if (canAnimate() && !inTransition()) animateChanges(list, places, next);
        places = next;
    });
    const size = new ResizeObserver(() => (places = measure()));
    list.dataset.lively = '';
    rows.observe(list, { childList: true });
    size.observe(list);
    return () => {
        delete list.dataset.lively;
        rows.disconnect();
        size.disconnect();
    };
}

/** `enliven` for a list rendered by React. */
export function useLively(ref: RefObject<HTMLElement | null>, enabled = true): void {
    useEffect(() => {
        const list = ref.current;
        if (!enabled || !list || typeof document.getAnimations !== 'function') return undefined;
        return enliven(list);
    }, [ref, enabled]);
}
