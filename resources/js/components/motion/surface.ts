/**
 * A surface and the control that opens it are one body (#391): `grow` takes the surface from the
 * control's box, corners and look to its own, `fold` takes it back. Nothing here changes layout for
 * React or for assistive technology: the surface is in place and focusable from the first frame.
 */
import { cascade } from './cascade';
import { copyOf, exitLayer, ghostOf } from './copies';
import { type Press, pressOn, recentPress } from './press';
import { canAnimate, FADE_OUT, px, TEMPO, whenDone } from './tempo';

type Box = Pick<DOMRect, 'left' | 'top' | 'width' | 'height'>;

export type GrowOptions = {
    /** Grow out of this control instead of the one just pressed; `null` rises from the centre. */
    from?: HTMLElement | null;
    /** The control stays in sight: a panel that hangs under its button. */
    keep?: boolean;
};

/** The control a surface came from, and how to show it again. */
type Origin = { control: HTMLElement; show: () => void };

const origins = new WeakMap<Element, Origin>();
/** Folds still running into a control, so a quick reopen starts clean. */
const landing = new WeakMap<Element, () => void>();

/** A box the eye can follow: has a size and touches the window. */
function visible(box: DOMRect): boolean {
    const inWidth = box.width > 0 && box.right > 0 && box.left < window.innerWidth;
    return inWidth && box.height > 0 && box.bottom > 0 && box.top < window.innerHeight;
}

/** The corner radius as drawn: a pill's huge radius is really half its height. */
function radiusOf(element: Element, box: Box): string {
    const radius = Number.parseFloat(getComputedStyle(element).borderTopLeftRadius) || 0;
    return px(Math.min(radius, Math.min(box.width, box.height) / 2));
}

/** One step of a surface between two boxes; free of the limits its own styles put on it. */
function frame(box: Box, borderRadius: string): Keyframe {
    return {
        width: px(box.width),
        height: px(box.height),
        minWidth: '0',
        minHeight: '0',
        maxWidth: 'none',
        maxHeight: 'none',
        overflow: 'hidden',
        borderRadius,
    };
}

/** Holds the content at its final size and place while the surface around it changes. */
function pinned(pane: HTMLElement, box: Box): () => () => void {
    const content = pane.querySelector<HTMLElement>(':scope > [data-morph]');
    if (!content) return () => () => undefined;
    const at = content.getBoundingClientRect();
    const styles = {
        position: 'absolute',
        top: px(at.top - box.top - pane.clientTop),
        left: '50%',
        width: px(at.width),
        height: px(at.height),
        'margin-left': px(at.left - (box.left + box.width / 2)),
    };
    return () => {
        for (const [name, value] of Object.entries(styles)) content.style.setProperty(name, value);
        return () => Object.keys(styles).forEach((name) => content.style.removeProperty(name));
    };
}

/** Takes the pane from one box to its own place, whatever positions it. It holds its size until cancelled. */
function stretch(pane: HTMLElement, start: Box, startRadius: string, end: Box): Animation {
    const steps = [frame(start, startRadius), frame(end, radiusOf(pane, end))];
    const sizing = pane.animate(steps, { ...TEMPO.surface, fill: 'forwards' });
    const small = pane.getBoundingClientRect();
    const away = `translate(${px(start.left - small.left)}, ${px(start.top - small.top)})`;
    pane.animate([{ transform: away }, { transform: 'none' }], TEMPO.surface);
    return sizing;
}

/** Hides a control without taking it out of layout or focus; returns how to show it again. */
function hide(control: HTMLElement): () => void {
    if (!control.isConnected) return () => undefined;
    const veil = control.animate([{ opacity: 0 }, { opacity: 0 }], { duration: 1, fill: 'forwards' });
    return () => veil.cancel();
}

/** The surface wears the control's look for its first moments. */
function wear(pane: HTMLElement, control: HTMLElement) {
    const ghost = ghostOf(control);
    pane.append(ghost);
    whenDone(
        [ghost.animate([{ opacity: 1 }, { opacity: 0 }], { duration: 190, easing: 'ease-out', fill: 'forwards' })],
        () => ghost.remove(),
    );
}

/** Without a control to come from, the surface rises into place. */
function rise(pane: HTMLElement) {
    pane.animate(
        [
            { opacity: 0, transform: 'translateY(18px) scale(0.97)' },
            { opacity: 1, transform: 'none' },
        ],
        TEMPO.surface,
    );
    cascade(pane);
}

/** Opens a surface that is already in its final place, out of the control that was pressed. */
export function grow(pane: HTMLElement, { from, keep = false }: GrowOptions = {}): void {
    delete pane.dataset.leaving;
    if (!canAnimate()) return;
    const press: Press | null = from === undefined ? recentPress() : from && pressOn(from);
    if (!press || !visible(press.box) || pane.contains(press.control)) return rise(pane);
    landing.get(press.control)?.();
    const end = pane.getBoundingClientRect();
    const pin = pinned(pane, end);
    const startRadius = press.control.isConnected ? radiusOf(press.control, press.box) : px(press.box.height / 2);
    const sizing = stretch(pane, press.box, startRadius, end);
    const unpin = pin();
    whenDone([sizing], () => {
        unpin();
        sizing.cancel();
    });
    const control = press.control.isConnected ? press.control : (press.home ?? press.control);
    origins.set(pane, { control, show: keep ? () => undefined : hide(control) });
    wear(pane, press.control);
    cascade(pane);
}

/** A surface on its way out: a copy in the exit layer, exactly over the original. */
export type Lifted = { layer: HTMLElement; copy: HTMLElement; start: DOMRect; dim: Animation[] };

/** The page behind a modal lights up again as the modal goes. */
function undim(layer: HTMLElement, pane: HTMLElement): Animation[] {
    if (pane.tagName !== 'DIALOG') return [];
    const veil = document.createElement('div');
    veil.className = 'ax-exit-dim';
    veil.style.background = getComputedStyle(pane, '::backdrop').backgroundColor;
    layer.append(veil);
    return [veil.animate([{ opacity: 1 }, { opacity: 0 }], { duration: 280, easing: 'ease-out', fill: 'forwards' })];
}

/** Call while the pane is still in the document, right before it goes. */
export function lift(pane: HTMLElement): Lifted | null {
    if (!canAnimate() || !pane.isConnected) return null;
    const start = pane.getBoundingClientRect();
    if (!visible(start)) return null;
    const pin = pinned(pane, start);
    const { copy, restore } = copyOf(pane);
    const layer = exitLayer();
    const dim = undim(layer, pane);
    Object.assign(copy.style, {
        position: 'fixed',
        margin: '0',
        inset: 'auto',
        left: px(start.left),
        top: px(start.top),
    });
    Object.assign(copy.style, frame(start, radiusOf(pane, start)));
    layer.append(copy);
    pin();
    const content = pane.querySelector<HTMLElement>(':scope > [data-morph]');
    const held = copy.querySelector<HTMLElement>(':scope > [data-morph]');
    if (content && held) held.style.cssText = content.style.cssText;
    restore();
    pane.dataset.leaving = '';
    return { layer, copy, start, dim };
}

/** The copy sinks and fades where it is: its control is gone, or it never had one. */
function sink(copy: HTMLElement): Animation {
    return copy.animate(
        [
            { opacity: 1, transform: 'none' },
            { opacity: 0, transform: 'translateY(10px) scale(0.975)' },
        ],
        { duration: 190, easing: FADE_OUT.easing, fill: 'forwards' },
    );
}

/** The copy shrinks into the control and takes on its look before it lands. */
function shrink({ copy, start }: Lifted, control: HTMLElement): Animation {
    const box = control.getBoundingClientRect();
    const place = (at: Box) => ({ left: px(at.left), top: px(at.top) });
    const timing = { ...TEMPO.fold, fill: 'forwards' } as const;
    copy.querySelector(':scope > [data-morph]')?.animate([{ opacity: 1 }, { opacity: 0 }], {
        ...FADE_OUT,
        fill: 'forwards',
    });
    const ghost = ghostOf(control);
    copy.append(ghost);
    ghost.animate([{ opacity: 0 }, { opacity: 0, offset: 0.3 }, { opacity: 1, offset: 0.75 }, { opacity: 1 }], {
        duration: TEMPO.fold.duration,
        fill: 'both',
    });
    return copy.animate(
        [
            { ...frame(start, radiusOf(copy, start)), ...place(start) },
            { ...frame(box, radiusOf(control, box)), ...place(box) },
        ],
        timing,
    );
}

/** Ends a lifted surface in a control, or lets it sink. `done` runs when nothing of it is left. */
export function land(lifted: Lifted, control: HTMLElement | null, done: () => void = () => undefined): void {
    const target = control?.isConnected && visible(control.getBoundingClientRect()) ? control : null;
    const travel = target ? shrink(lifted, target) : sink(lifted.copy);
    let ended = false;
    const end = () => {
        if (ended) return;
        ended = true;
        if (target) landing.delete(target);
        lifted.layer.remove();
        done();
    };
    if (target) landing.set(target, end);
    whenDone([travel, ...lifted.dim], end);
}

/** Shows the control of a surface that went away without folding. */
export function release(pane: HTMLElement): void {
    origins.get(pane)?.show();
    origins.delete(pane);
}

/** Closes a surface into the control it came from. Call it before the surface leaves the document. */
export function fold(pane: HTMLElement): void {
    const origin = origins.get(pane);
    origins.delete(pane);
    const lifted = lift(pane);
    if (!lifted) return origin?.show();
    land(lifted, origin?.control ?? null, origin?.show);
}
