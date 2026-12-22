/**
 * Content that turns into other content where it stands (#405). React changes the page at once, so what was there
 * fades out as a copy laid over what took its place, and nothing is blank on the way.
 */
import { anonymize, discard, layerOver } from './copies';
import { sideOf } from './flow';
import { canAnimate, FADE_IN, FADE_OUT, px, TEMPO, whenDone } from './tempo';

type Look = Partial<Record<(typeof INHERITED)[number] | Place, string>>;
type Place =
    | 'position'
    | 'left'
    | 'right'
    | 'top'
    | 'width'
    | 'minWidth'
    | 'maxWidth'
    | 'height'
    | 'minHeight'
    | 'margin'
    | 'boxSizing'
    | 'textIndent'
    | 'transform'
    | 'transition'
    | 'alignContent'
    | 'opacity'
    | 'clipPath';
type Span = { left: number; right: number };
type Box = Span & { top: number; bottom: number };

/** What a text takes from the page around it. Its copy stands elsewhere and must look the same. */
const INHERITED = [
    'color',
    'fontFamily',
    'fontSize',
    'fontStyle',
    'fontWeight',
    'fontVariantNumeric',
    'letterSpacing',
    'lineHeight',
    'textAlign',
    'textTransform',
    'whiteSpace',
    'overflowWrap',
    'wordBreak',
    'padding',
] as const;
/** Laying out a part again in every frame is only smooth while it is small. */
const SIZED_NODES = 700;
/** A whole part takes a little longer to go than a few words. */
const PART_MS = 200;
/** Smaller than this is only there for assistive technology. */
const SEEN_PX = 5;

const size = (value: string) => Number.parseFloat(value) || 0;

/** Brings an element in from nothing to its own opacity. */
export function fadeIn(element: Element): void {
    element.animate([{ opacity: 0 }, { opacity: getComputedStyle(element).opacity || '1' }], FADE_IN);
}

function fadeOut(copy: HTMLElement, duration: number = FADE_OUT.duration): void {
    const steps = [{ opacity: copy.style.opacity || '1' }, { opacity: 0 }];
    whenDone([copy.animate(steps, { ...FADE_OUT, duration, fill: 'forwards' })], () => discard(copy));
}

/** How a copy must be dressed to look as `source` does where it stands. */
function lookOf(source: Element): Look {
    const style = getComputedStyle(source);
    const look: Look = { opacity: style.opacity };
    for (const name of INHERITED) look[name] = style[name];
    /* A cell centres its text by itself; out of its table it is a plain box. */
    if (style.display === 'table-cell' && style.verticalAlign === 'middle') look.alignContent = 'center';
    return look;
}

/** What the scrollers from `holder` up cut from a box, as a clip; null when nothing of the box is in sight. */
export function clipFor(holder: Element | null, box: Box): string | null {
    let [left, top, right, bottom] = [0, 0, window.innerWidth, window.innerHeight];
    for (let node = holder; node && !node.matches('dialog, [data-soft]'); node = node.parentElement) {
        const { overflowX, overflowY } = getComputedStyle(node);
        if (![overflowX, overflowY].some((value) => value && value !== 'visible')) continue;
        const frame = node.getBoundingClientRect();
        [left, top] = [Math.max(left, frame.left), Math.max(top, frame.top)];
        [right, bottom] = [Math.min(right, frame.right), Math.min(bottom, frame.bottom)];
    }
    if (box.right <= left || box.left >= right || box.bottom <= top || box.top >= bottom) return null;
    const cuts = [top - box.top, box.right - right, box.bottom - bottom, left - box.left].map((cut) =>
        Math.max(0, cut),
    );
    return cuts.some((cut) => cut > 0) ? `inset(${cuts.map(px).join(' ')})` : 'none';
}

/** The width a text can use: the nearest block around it, without the padding. */
function roomAround(element: HTMLElement): Span {
    let block = element.parentElement ?? element;
    while (getComputedStyle(block).display === 'inline' && block.parentElement) block = block.parentElement;
    const style = getComputedStyle(block);
    const { left, right } = block.getBoundingClientRect();
    return {
        left: left + size(style.borderLeftWidth) + size(style.paddingLeft),
        right: right - size(style.borderRightWidth) - size(style.paddingRight),
    };
}

/** An inline box is as tall as its letters, its copy as tall as a line: how far up the copy starts. */
function leadingOf(style: CSSStyleDeclaration, height: number): number {
    if (style.display !== 'inline' || !size(style.lineHeight)) return 0;
    const edges = [style.paddingTop, style.paddingBottom, style.borderTopWidth, style.borderBottomWidth].map(size);
    return (size(style.lineHeight) + edges.reduce((a, b) => a + b, 0) - height) / 2;
}

/** Where a text of another length starts, keeping to the side the new one keeps to: left, middle or right. */
function anchorOf(box: DOMRect, room: Span, home: DOMRect): Look {
    const [before, behind] = [box.left - room.left, room.right - box.right];
    if (before > 1 && Math.abs(before - behind) < 2) {
        const middle = (box.left + box.right) / 2 - home.left;
        return { left: px(middle), maxWidth: px(room.right - room.left), transform: 'translateX(-50%)' };
    }
    if (before > 1 && behind < 1) return { right: px(home.right - box.right), maxWidth: px(box.right - room.left) };
    return { left: px(box.left - home.left), maxWidth: px(Math.max(box.width, room.right - box.left)) };
}

/** Where the earlier words of an element stood. They may be longer than the new ones: the copy takes its own width. */
function placeOfWords(element: HTMLElement, box: DOMRect, home: DOMRect): Look {
    const style = getComputedStyle(element);
    const room = roomAround(element);
    const lines = element.getClientRects();
    if (style.display === 'inline' && lines.length > 1) {
        const [first] = lines;
        return {
            left: px(room.left - home.left),
            top: px(first.top - leadingOf(style, first.height) - home.top),
            width: px(room.right - room.left),
            textIndent: px(first.left - room.left),
        };
    }
    const cut = Boolean(style.overflowX) && style.overflowX !== 'visible';
    return {
        top: px(box.top - leadingOf(style, box.height) - home.top),
        width: 'max-content',
        minWidth: px(box.width),
        minHeight: px(style.display === 'inline' ? 0 : box.height),
        ...(cut ? { left: px(box.left - home.left), maxWidth: px(box.width) } : anchorOf(box, room, home)),
    };
}

/** Exactly over a box: for parts, whose earlier size is known. */
function placeOfPart(_: HTMLElement, box: DOMRect, home: DOMRect): Look {
    const at = { left: px(box.left - home.left), top: px(box.top - home.top) };
    return { ...at, width: px(box.width), height: px(box.height) };
}

const LAID: Look = { position: 'absolute', margin: '0', boxSizing: 'border-box', transition: 'none' };

type Plan = { copy: HTMLElement; layer: HTMLElement; look: Look };

/** What it takes to show an element's earlier content over it; null when it is out of sight. */
function planFor(element: HTMLElement, copy: HTMLElement, placeOf: typeof placeOfWords): Plan | null {
    const box = element.getBoundingClientRect();
    const clipPath = clipFor(element.parentElement, box);
    if (clipPath === null) return null;
    anonymize(copy);
    const layer = layerOver(element);
    const place = placeOf(element, box, layer.getBoundingClientRect());
    return { copy, layer, look: { ...lookOf(element), ...LAID, ...place, clipPath } };
}

function show({ copy, layer, look }: Plan, duration?: number) {
    Object.assign(copy.style, look);
    layer.append(copy);
    fadeOut(copy, duration);
}

/** The earlier words of each element fade out in its place while the new ones come in. */
export function reword(elements: HTMLElement[], past: (node: Node) => Node): void {
    const shown = elements.filter((element) => element.getClientRects().length > 0);
    const plans = shown.map((element) => {
        const copy = past(element) as HTMLElement;
        const saidSomething = copy.childElementCount > 0 || copy.textContent?.trim();
        return saidSomething ? planFor(element, copy, placeOfWords) : null;
    });
    for (const plan of plans) if (plan) show(plan);
    shown.forEach(fadeIn);
}

/** Everything inside an element changed at once: its earlier content fades out over the new one, as a whole. */
export function turnOver(element: HTMLElement, past: (node: Node) => Node): void {
    const plan = planFor(element, past(element) as HTMLElement, placeOfPart);
    if (plan) show(plan, PART_MS);
    fadeIn(element);
}

/** Takes a copy that stands in the page out of its flow, exactly where it is, and lets it fade. */
export function fadeFromPage(copy: HTMLElement): void {
    const { width, height } = copy.getBoundingClientRect();
    const plan = width * height < SEEN_PX ? null : planFor(copy, copy, placeOfPart);
    if (plan) show(plan, PART_MS);
    else copy.remove();
}

/** One part takes the place of another: `copy`, of the old one, fades out over the new one, which grows from its size. */
export function turnInto(now: HTMLElement, copy: HTMLElement): void {
    if (!canAnimate()) return;
    const side = sideOf(now);
    /* The old part is measured alone, as it stood: beside the new one a row would share its width out again. */
    const { position } = now.style;
    now.style.position = 'absolute';
    now.before(copy);
    const from = side && copy.getBoundingClientRect()[side];
    fadeFromPage(copy);
    now.style.position = position;
    fadeIn(now);
    if (!side || !from || now.getElementsByTagName('*').length > SIZED_NODES) return;
    const to = now.getBoundingClientRect()[side];
    if (Math.abs(to - from) < 1) return;
    const steps = [from, to].map((value) => ({ [side]: px(value), overflow: 'clip', boxSizing: 'border-box' }));
    now.animate(steps, TEMPO.move);
}
