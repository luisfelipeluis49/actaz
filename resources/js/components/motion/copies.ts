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

function anonymize(copy: HTMLElement) {
    for (const element of [copy, ...copy.querySelectorAll('*')]) {
        for (const name of [...IDENTITY, ...GLASS]) element.removeAttribute(name);
    }
    copy.setAttribute('aria-hidden', 'true');
    copy.inert = true;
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
    const ghost = control.cloneNode(true) as HTMLElement;
    anonymize(ghost);
    ghost.querySelectorAll('canvas').forEach((canvas) => canvas.remove());
    ghost.classList.add('ax-ghost');
    return ghost;
}

/** A layer over everything, dialogs included, for copies on their way out. */
export function exitLayer(): HTMLElement {
    const layer = document.createElement('div');
    layer.className = 'ax-exit-layer';
    layer.dataset.uiApp = '';
    layer.setAttribute('aria-hidden', 'true');
    layer.setAttribute('popover', 'manual');
    layer.inert = true;
    document.body.append(layer);
    layer.showPopover?.();
    return layer;
}
