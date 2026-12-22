/**
 * A card never jumps from one lane to another: React puts it in its new place at once, and a copy of
 * it flies there over the board (docs/design/design-system.md, "Movement").
 */
import { flushSync } from 'react-dom';

import { canAnimate, TEMPO } from '../../motion';
import { land, type Lifted, lift } from '../../motion/surface';
import { veil } from '../flight';

const cardOf = (id: number) => document.querySelector<HTMLElement>(`[data-card="${id}"]`);
/** A folded lane shows no cards: its count stands for them. */
const countOf = (stage: number) => document.querySelector<HTMLElement>(`[data-lane="${stage}"] [data-count]`);

/** Focus follows the card to its lane, or to the lane itself when it does not show the card. */
export function focusCard(card: number, stage: number): void {
    const place = document.getElementById(`opportunity-${card}`) ?? document.getElementById(`funnel-stage-${stage}`);
    place?.focus({ preventScroll: true });
}

/** What opens next grows out of the lane's count. This click reaches no handler: only the kit's ear for presses. */
export function comeFromLane(stage: number): void {
    countOf(stage)?.dispatchEvent(new MouseEvent('click', { bubbles: false }));
}

/** A copy of the card, or only where it was when its lane is folded. Nothing at all when nothing moves. */
export type Flight = Lifted | DOMRect | null;

function copyOf(card: HTMLElement): Lifted | null {
    const lifted = lift(card);
    delete card.dataset.leaving;
    return lifted;
}

export function pickUp(card: number, stage: number): Flight {
    // A menu that has just closed is still inside the card until React draws again.
    flushSync(() => undefined);
    const source = cardOf(card);
    return source ? copyOf(source) : (countOf(stage)?.getBoundingClientRect() ?? null);
}

/** Out of a folded lane the card grows from the lane's count. */
function takeOff(flight: Flight, target: HTMLElement | null): Lifted | null {
    if (!flight || 'copy' in flight) return flight;
    const lifted = target && copyOf(target);
    return lifted && { ...lifted, start: flight };
}

/** Scrolls a long lane to the card. The returned function slides the others there, once the card is measured. */
function scrollTo(card: HTMLElement): () => void {
    const lane = card.closest<HTMLElement>('[data-lane-scroll]');
    const before = lane?.scrollTop ?? 0;
    card.scrollIntoView({ block: 'nearest' });
    const moved = (lane?.scrollTop ?? 0) - before;
    return () => {
        if (!moved || !canAnimate()) return;
        const away = { transform: `translateY(${moved}px)` };
        card.parentElement?.animate([away, { transform: 'none' }], TEMPO.move);
    };
}

type Landing = {
    card: number;
    /** The lane it goes to. */
    stage: number;
    /** Puts the card there in React's state. */
    change: () => void;
    /** Runs once the card has landed. */
    done?: () => void;
};

/** Ends the flight where the card is after `change`. */
export function putDown(flight: Flight, { card, stage, change, done }: Landing): void {
    flushSync(change);
    const target = cardOf(card);
    const lifted = takeOff(flight, target);
    if (!lifted) return done?.();
    if (!target) return land(lifted, countOf(stage), done);
    const slide = scrollTo(target);
    const show = veil(target);
    land(lifted, target, () => {
        show();
        done?.();
    });
    slide();
}
