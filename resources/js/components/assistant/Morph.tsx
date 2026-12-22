/**
 * The kit's `Unfold` for things that bring their own look and size: a control becomes what it opens,
 * in place, and is the control again when that is done. Everything beside the control fades. Both
 * start at the same left edge, so what is written there must not move while the surface grows.
 */
import { type MouseEvent, type ReactNode, type RefObject, useLayoutEffect, useRef } from 'react';

import { canAnimate, grow, TEMPO } from '../motion';
import { land, type Lifted, lift } from '../motion/surface';
import { px, type Timing } from '../motion/tempo';
import { Alive, Parting, useLife } from './rooms';

type Leaving = { lifted: Lifted | null; width: number; height: number; hadFocus: boolean } | null;

/** The control that opens it carries this attribute. */
export const MORPH_CONTROL = { 'data-morph-control': '' };

const controlIn = (box: HTMLElement) => box.querySelector<HTMLElement>('[data-morph-control]');

/** The kit keeps the content centred while the surface changes: this holds it at its left edge instead. */
function holdLeft(surface: HTMLElement, by: [from: number, to: number], timing: Timing) {
    const content = surface.querySelector(':scope > [data-morph] > *');
    if (!content || !canAnimate()) return;
    const steps = by.map((x) => ({ transform: `translateX(${px(x)})` }));
    content.animate(steps, { ...timing, fill: 'forwards' });
}

/** The label of the control goes first, then what it opened comes in on the same line. */
function comeAfterLabel(surface: HTMLElement) {
    if (!canAnimate()) return;
    surface
        .querySelector(':scope > [data-morph]')
        ?.animate([{ opacity: 0 }, { opacity: 0, offset: 0.25 }, { opacity: 1 }], { duration: 380 });
}

type OpenedProps = { from: RefObject<number>; leaving: RefObject<Leaving>; children: ReactNode };

function Opened({ from, leaving, children }: OpenedProps) {
    const ref = useRef<HTMLDivElement>(null);
    const life = useLife();
    useLayoutEffect(() => {
        const pane = ref.current;
        if (!pane) return undefined;
        const wider = pane.offsetWidth - from.current;
        grow(pane);
        holdLeft(pane, [wider / 2, 0], TEMPO.surface);
        comeAfterLabel(pane);
        return () => {
            const { offsetWidth: width, offsetHeight: height, parentElement: box } = pane;
            const hadFocus = pane.contains(document.activeElement);
            /* Lifting empties the pane for a moment: without its height a scrolled list would jump. */
            if (box) box.style.minHeight = px(height);
            leaving.current = { width, height, hadFocus, lifted: lift(pane) };
        };
    }, [from, leaving]);
    return (
        <div ref={ref} className="relative rounded-[1.25rem]">
            <div data-morph>
                <div>
                    <Alive life={life}>{children}</Alive>
                </div>
            </div>
        </div>
    );
}

/** The copy lands in the control, which is back in its place, and the room around it closes. */
function useLanding(box: RefObject<HTMLDivElement | null>, leaving: RefObject<Leaving>, open: boolean) {
    useLayoutEffect(() => {
        const element = box.current;
        const last = leaving.current;
        if (open || !element || !last) return;
        leaving.current = null;
        const control = controlIn(element);
        if (last.hadFocus) control?.focus({ preventScroll: true });
        const closed = (element.firstElementChild as HTMLElement).offsetHeight;
        if (last.lifted) element.animate([{ height: px(last.height) }, { height: px(closed) }], TEMPO.fold);
        element.style.minHeight = '';
        if (!last.lifted) return;
        const veil = control?.animate([{ opacity: 0 }, { opacity: 0 }], { duration: 1, fill: 'forwards' });
        land(last.lifted, control, () => veil?.cancel());
        if (control) holdLeft(last.lifted.copy, [0, (last.width - control.offsetWidth) / 2], TEMPO.fold);
    }, [box, leaving, open]);
}

type MorphProps = { open: boolean; closed: ReactNode; className?: string; children: ReactNode };

export function Morph({ open, closed, className, children }: MorphProps) {
    const box = useRef<HTMLDivElement>(null);
    const leaving = useRef<Leaving>(null);
    const from = useRef(0);
    useLanding(box, leaving, open);
    const measure = ({ target }: MouseEvent) => {
        const control = (target as Element).closest<HTMLElement>('[data-morph-control]');
        if (control) from.current = control.offsetWidth;
    };
    return (
        <div ref={box} onClickCapture={measure} className={className}>
            {open ? (
                <Opened from={from} leaving={leaving}>
                    {children}
                </Opened>
            ) : (
                <Parting>{closed}</Parting>
            )}
        </div>
    );
}
