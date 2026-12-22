/** Elements that join or leave the page flow: their room opens and closes, neighbours never jump. */
import { copyOf } from './copies';
import { canAnimate, px, TEMPO, whenDone } from './tempo';

/** `block` for rows, fields and notices; `inline` for icons and chips that sit in a line. */
export type Axis = 'block' | 'inline';

const SIDES = {
    block: { size: 'height', gap: 'rowGap', before: 'marginTop', after: 'marginBottom' },
    inline: { size: 'width', gap: 'columnGap', before: 'marginLeft', after: 'marginRight' },
} as const;

const EDGES = {
    block: ['paddingTop', 'paddingBottom', 'borderTopWidth', 'borderBottomWidth'],
    inline: ['paddingLeft', 'paddingRight', 'borderLeftWidth', 'borderRightWidth'],
} as const;

/** The gap the parent adds next to a child, which must close together with it. */
function gapAround(element: Element, axis: Axis): number {
    const parent = element.parentElement;
    if (!parent || parent.childElementCount < 2) return 0;
    return Number.parseFloat(getComputedStyle(parent)[SIDES[axis].gap]) || 0;
}

const FLOWS = ['block', 'flex', 'grid', 'flow-root', 'list-item'];
/** What these hold is followed by their own height; opening room inside would move it twice. */
export const FOLLOWED = '[data-morph], [data-follows]';
/** Room opens sideways only for controls and chips; a taller part would wrap its text again in every frame. */
const ROW_HEIGHT = 56;

/** How an element stands among its neighbours: down a column, along a row, or neither. */
function standingOf(element: HTMLElement): Axis | null {
    const { display, position } = getComputedStyle(element);
    if (!FLOWS.includes(display) || position === 'absolute' || position === 'fixed') return null;
    const parent = getComputedStyle(element.parentElement as HTMLElement);
    if (['block', 'flow-root', 'list-item'].includes(parent.display)) return 'block';
    if (!parent.display.endsWith('flex')) return null;
    return parent.flexDirection.startsWith('column') ? 'block' : 'inline';
}

/** The way an element's whole room can open or close, if it can. */
export function axisOf(element: HTMLElement): Axis | null {
    const axis = standingOf(element);
    if (axis === 'inline') return element.getBoundingClientRect().height > ROW_HEIGHT ? null : axis;
    return element.closest(FOLLOWED) ? null : axis;
}

/** The side along which an element can grow from the size of the one it replaces. */
export function sideOf(element: HTMLElement): 'height' | 'width' | null {
    const axis = standingOf(element);
    if (!axis || element.closest(FOLLOWED)) return null;
    return axis === 'inline' && element.getBoundingClientRect().height <= ROW_HEIGHT ? 'width' : 'height';
}

/** An element with no room of its own, and the same element as it stands. */
function roomFrames(element: HTMLElement, axis: Axis): Keyframe[] {
    const style = getComputedStyle(element);
    const { size, before, after } = SIDES[axis];
    const closed: Keyframe = { opacity: 0, overflow: 'clip', [size]: '0px' };
    const open: Keyframe = { opacity: 1, overflow: 'clip', [size]: px(element.getBoundingClientRect()[size]) };
    for (const edge of EDGES[axis]) {
        closed[edge] = '0px';
        open[edge] = style[edge];
    }
    /* The gap closes on the side of the neighbour: above a row, or after an icon that leads a label. */
    const [near, far] = element.previousElementSibling ? [before, after] : [after, before];
    closed[near] = px(-gapAround(element, axis));
    closed[far] = '0px';
    open[before] = style[before];
    open[after] = style[after];
    return [closed, open];
}

/** Opens room for an element that just arrived in the flow. */
export function makeRoom(element: HTMLElement, axis: Axis = 'block'): void {
    if (!canAnimate() || !element.isConnected) return;
    element.animate(roomFrames(element, axis), TEMPO.move);
}

/** Closes the room of a copy that stands where something was, and takes it away. */
export function foldAway(copy: HTMLElement, axis: Axis = 'block', frames = roomFrames(copy, axis).reverse()): void {
    whenDone([copy.animate(frames, { ...TEMPO.fold, fill: 'forwards' })], () => copy.remove());
}

/** Closes the room of an element that is about to go. Call it while the element is still in place. */
export function closeRoom(element: HTMLElement, axis: Axis = 'block'): void {
    if (!canAnimate() || !element.isConnected || element.offsetHeight === 0) return;
    const frames = roomFrames(element, axis).reverse();
    const { copy, restore } = copyOf(element);
    element.before(copy);
    restore();
    foldAway(copy, axis, frames);
}

/** A change smaller than this is part of a movement that is already running. */
const JUMP_PX = 10;

/**
 * Keeps a surface from jumping when what it holds changes size: `frame` follows `content` from its
 * old height to the new one. Returns how to stop.
 */
export function followHeight(frame: HTMLElement, content: HTMLElement): () => void {
    if (typeof ResizeObserver === 'undefined') return () => undefined;
    frame.dataset.follows = '';
    let height = content.offsetHeight;
    let running: Animation | null = null;
    const observer = new ResizeObserver(() => {
        const next = content.offsetHeight;
        const change = next - height;
        const shown = running ? frame.getBoundingClientRect().height : frame.offsetHeight - change;
        height = next;
        if (Math.abs(change) < JUMP_PX || next === 0 || content.style.position === 'absolute' || !canAnimate()) return;
        running?.cancel();
        const steps = [shown, frame.offsetHeight].map((value) => ({ height: px(value), overflow: 'clip' }));
        const animation = frame.animate(steps, TEMPO.move);
        running = animation;
        whenDone([animation], () => {
            if (running === animation) running = null;
        });
    });
    observer.observe(content);
    return () => observer.disconnect();
}
