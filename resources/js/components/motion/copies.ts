/** Inert, anonymous copies: what the eye still sees while React's tree is already in its final state. */

/** Drops what would make a copy count as the real thing: ids, field names, live-region roles, glass hosts. */
const IDENTITY = [
    'id',
    'name',
    'for',
    'role',
    'aria-live',
    'aria-labelledby',
    'aria-describedby',
    'autofocus',
    'popover',
];
const GLASS = ['data-glass-host', 'data-glass-ready', 'data-glass-popup'];

/** Only for the eye. The attribute too: drawings have no `inert` property. */
function makeInert(element: HTMLElement) {
    element.setAttribute('aria-hidden', 'true');
    element.setAttribute('inert', '');
    element.inert = true;
}

export function anonymize(copy: HTMLElement): void {
    for (const element of [copy, ...copy.querySelectorAll<HTMLElement>('*')]) {
        for (const name of [...IDENTITY, ...GLASS]) element.removeAttribute(name);
        element.style?.removeProperty('view-transition-name');
    }
    makeInert(copy);
}

/** What a clone does not carry over by itself: the choice in a select and scroll offsets. */
function copyState(source: HTMLElement, copy: HTMLElement) {
    const selects = copy.querySelectorAll('select');
    source.querySelectorAll('select').forEach((select, i) => {
        if (selects[i]) selects[i].value = select.value;
    });
    const scrollers = copy.querySelectorAll('[data-morph-scroll]');
    source.querySelectorAll('[data-morph-scroll]').forEach((scroller, i) => {
        if (scrollers[i]) scrollers[i].scrollTop = scroller.scrollTop;
    });
}

/** The children of a `<dialog>` in a plain box: a copied dialog would bring the browser's own layout. */
function boxFrom(dialog: HTMLElement): HTMLElement {
    const box = document.createElement('div');
    box.className = dialog.className;
    for (const { name, value } of Array.from(dialog.attributes)) {
        if (name.startsWith('data-')) box.setAttribute(name, value);
    }
    box.append(...Array.from(dialog.childNodes, (child) => child.cloneNode(true)));
    return box;
}

const copied = new WeakSet<Element>();

/** Whether an element that is gone already left a copy, so a list around it does not add another. */
export const hasLeft = (element: Element) => copied.has(element);

/** A copy of an element that is leaving. Append it, then call `restore` for choices and scroll. */
export function copyOf(source: HTMLElement): { copy: HTMLElement; restore: () => void } {
    copied.add(source);
    const copy = source.tagName === 'DIALOG' ? boxFrom(source) : (source.cloneNode(true) as HTMLElement);
    anonymize(copy);
    return { copy, restore: () => copyState(source, copy) };
}

/** The look of a control stretched over a surface that grows out of it, or lands in it. */
export function ghostOf(control: HTMLElement): HTMLElement {
    copied.add(control);
    const ghost = control.cloneNode(true) as HTMLElement;
    anonymize(ghost);
    ghost.querySelectorAll('canvas').forEach((canvas) => canvas.remove());
    ghost.classList.add('ax-ghost');
    return ghost;
}

function inertLayer(className: string): HTMLElement {
    const layer = document.createElement('div');
    layer.className = className;
    makeInert(layer);
    return layer;
}

/** A layer over everything, dialogs included, for copies of surfaces on their way out. */
export function exitLayer(): HTMLElement {
    const layer = inertLayer('ax-exit-layer');
    layer.dataset.uiApp = '';
    layer.setAttribute('popover', 'manual');
    document.body.append(layer);
    layer.showPopover?.();
    return layer;
}

/**
 * The layer for copies of what an element's own surface showed. It is part of that surface, so the shell, panels and
 * dialogs in front of the element stay in front of its copies too. `box` holds it closer: what cuts the box cuts them.
 */
export function layerOver(element: Element, box?: HTMLElement | null): HTMLElement {
    const surface = box ?? element.closest<HTMLElement>('dialog, [popover], [data-soft]');
    if (!surface) return exitLayer();
    const current = surface.querySelector<HTMLElement>(':scope > .ax-echo-layer');
    if (current) return current;
    const layer = inertLayer('ax-echo-layer');
    if (box) layer.style.position = 'relative';
    surface.append(layer);
    return layer;
}

/** Takes a copy away, and its layer with the last one. */
export function discard(copy: HTMLElement): void {
    const layer = copy.parentElement;
    copy.remove();
    if (layer?.childElementCount === 0) layer.remove();
}
