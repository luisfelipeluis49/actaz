import { type PointerEvent as ReactPointerEvent, type RefObject, useEffect, useRef, useState } from 'react';

import { carry, follow, type Hand, laneAt, type Point, scrollAlong } from './pointer';
import { type Flight, pickUp, putDown } from './travel';
import type { FunnelCard } from './types';

export type CardDrag = {
    card: FunnelCard;
    /** The lane where the card would land if it were dropped now. */
    over: number;
    /** The lanes that would take it. */
    targets: number[];
    height: number;
};

type Options = {
    board: RefObject<HTMLElement | null>;
    targetsOf: (card: FunnelCard) => number[];
    /** The last move is still on its way to the server: another one waits. */
    busy: boolean;
    /** The card was dropped on a lane that takes it. */
    onDrop: (card: FunnelCard, stage: number, flight: Flight) => void;
};

type Latest = RefObject<Options>;
type SetDrag = (drag: CardDrag | null) => void;

/** One drag, from the press on a card to its landing: on another lane, or back home. */
function track(at: Point, first: CardDrag, latest: Latest, setDrag: SetDrag): () => void {
    const { card, targets } = first;
    const home = card.stage_id;
    let hand: Hand | null = null;
    let over = home;
    const goHome = () => {
        putDown(hand?.release() ?? null, { card: card.id, stage: home, change: () => setDrag(null) });
    };
    return follow(at, {
        start: () => {
            const flight = pickUp(card.id, home);
            hand = flight && 'copy' in flight ? carry(flight, at) : null;
            setDrag(first);
        },
        move: (event) => {
            const board = latest.current.board.current;
            hand?.move(event);
            scrollAlong(board, event);
            const lane = laneAt(board, event);
            const next = lane !== null && targets.includes(lane) ? lane : home;
            if (next !== over) setDrag({ ...first, over: next });
            over = next;
        },
        drop: () => {
            if (over === home || latest.current.busy) goHome();
            else latest.current.onDrop(card, over, hand?.release() ?? null);
        },
        cancel: goHome,
    });
}

/** Dragging with a mouse. A finger scrolls the lanes instead: there, and on the keyboard, the card's menu moves it. */
export function useCardDrag(options: Options) {
    const [drag, setDrag] = useState<CardDrag | null>(null);
    const latest = useRef(options);
    const stop = useRef<() => void>(() => undefined);
    useEffect(() => {
        latest.current = options;
    });
    useEffect(() => () => stop.current(), []);

    const press = (event: ReactPointerEvent<HTMLElement>, card: FunnelCard) => {
        const targets = options.targetsOf(card);
        if (event.button !== 0 || event.pointerType !== 'mouse' || targets.length === 0) return;
        const at = { clientX: event.clientX, clientY: event.clientY };
        const first = { card, over: card.stage_id, targets, height: event.currentTarget.offsetHeight };
        stop.current = track(at, first, latest, setDrag);
    };
    return { drag, press, endDrag: () => setDrag(null) };
}
