/**
 * Lists whose rows arrive, leave and change places in front of the user (#391). It watches the DOM,
 * so any list or table body can use it and React keeps rendering plain children.
 */
import { type RefObject, useEffect } from 'react';

import { copyOf, discard, hasLeft, layerOver } from './copies';
import { clipFor } from './echo';
import { FOLLOWED } from './flow';
import { canAnimate, FADE_IN, FADE_OUT, px, TEMPO, whenDone } from './tempo';

type Place = { left: number; top: number; width: number; height: number; cells: number[] };

/** Rows that arrive together come in one after another, up to this many. */
const STAGGERED = 8;
const STEP_MS = 24;
/** Beyond this many changes the list was replaced, not edited: the old rows fade into the new ones where they stand. */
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

const headingsOf = (list: HTMLElement) => list.closest('table')?.querySelector<HTMLElement>('thead tr');

/** Where each column of a table starts. */
const columnsOf = (list: HTMLElement) =>
    Array.from(headingsOf(list)?.children ?? [], (cell) => (cell as HTMLElement).offsetLeft);

/** Other rows give the columns other widths: the headings and the rows that stay slide to their new places together. */
function slideColumns(rows: HTMLElement[], before: number[], after: number[]) {
    const shifts = after.map((left, i) => (before[i] ?? left) - left);
    if (rows.length > EDIT_LIMIT || shifts.every((shift) => Math.abs(shift) < 1)) return;
    for (const cells of rows.map((row) => Array.from(row.children)).filter((all) => all.length === shifts.length)) {
        cells.forEach((cell, i) => {
            cell.animate([{ transform: `translateX(${px(shifts[i])})` }, { transform: 'none' }], TEMPO.move);
        });
    }
}

/** What closes and opens with a list: the box around its table, or the list itself. */
function frameOf(list: HTMLElement): HTMLElement {
    const box = list.closest('table')?.parentElement;
    return box && box.childElementCount === 1 ? box : list;
}

/** The frame goes from its old height to the new one, so what follows the list slides instead of jumping. */
function resize(frame: HTMLElement, from: number): Animation | null {
    const to = frame.offsetHeight;
    if (Math.abs(to - from) < 1 || from === 0 || frame.closest(FOLLOWED)) return null;
    return frame.animate(
        [from, to].map((value) => ({ height: px(value), overflowY: 'clip' })),
        TEMPO.move,
    );
}

/** A copy of a row fades out where the row stood, if it was in sight. */
function leave(row: HTMLElement, place: Place, list: HTMLElement, layer: HTMLElement, calm: boolean) {
    const origin = originOf(list);
    const [left, top] = [origin.left + place.left, origin.top + place.top];
    const clipPath = clipFor(list, { left, top, right: left + place.width, bottom: top + place.height });
    if (clipPath === null) return;
    const home = layer.getBoundingClientRect();
    const box = housed(copyOf(row).copy, place);
    box.className += ` ${list.closest('table')?.className ?? ''}`;
    Object.assign(box.style, {
        position: 'absolute',
        left: px(left - home.left),
        top: px(top - home.top),
        width: px(place.width),
        margin: '0',
        clipPath,
    });
    layer.append(box);
    const away = calm ? { opacity: 0 } : { opacity: 0, transform: 'translateX(10px) scale(0.985)' };
    const steps = [{ opacity: 1, transform: 'none' }, away];
    whenDone([box.animate(steps, { ...FADE_OUT, duration: 200, fill: 'forwards' })], () => discard(box));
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
    if (removed.length === 0) return;
    /* Inside the box of a table the copies are cut by it as it closes. */
    const layer = layerOver(list, list.closest('table')?.parentElement);
    for (const row of removed) leave(row, before.get(row) as Place, list, layer, calm);
    if (layer.childElementCount === 0) layer.remove();
}

/**
 * Makes the rows of a list move. Returns how to stop. A list that is a card or a table closes and opens with its rows;
 * the column of a page (`framed: false`) has no frame to see.
 */
export function enliven(list: HTMLElement, { framed = true } = {}): () => void {
    const frame = frameOf(list);
    const measure = () =>
        new Map((Array.from(list.children).filter(isRow) as HTMLElement[]).map((r) => [r, placeOf(r, list)]));
    let places = measure();
    let columns = columnsOf(list);
    let height = frame.offsetHeight;
    let resizing: Animation | null = null;
    const rows = new MutationObserver(() => {
        const from = resizing ? frame.offsetHeight : height;
        resizing?.cancel();
        const [next, nextColumns] = [measure(), columnsOf(list)];
        height = frame.offsetHeight;
        if (canAnimate() && !inTransition()) {
            resizing = framed ? resize(frame, from) : null;
            const kept = [headingsOf(list), ...next.keys()].filter((row) => row && (places.has(row) || !next.has(row)));
            slideColumns(kept as HTMLElement[], columns, nextColumns);
            animateChanges(list, places, next);
        }
        [places, columns] = [next, nextColumns];
        const current = resizing;
        if (current) whenDone([current], () => (resizing = resizing === current ? null : resizing));
    });
    const size = new ResizeObserver(() => {
        if (resizing) return;
        [places, columns] = [measure(), columnsOf(list)];
        height = frame.offsetHeight;
    });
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
