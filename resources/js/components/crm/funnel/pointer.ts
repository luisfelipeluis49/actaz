/** What the mouse does to a card of the board: when a press becomes a drag, and the copy that follows it. */
import { TEMPO } from '../../motion';
import type { Lifted } from '../../motion/surface';

export type Point = { clientX: number; clientY: number };

/** Below this the pointer is still pressing the card, not dragging it. */
const START_PX = 6;
/** Near the side of a board wider than the window, it scrolls along. */
const EDGE_PX = 48;
const EDGE_STEP_PX = 12;

type Handlers = { start: () => void; move: (event: PointerEvent) => void; drop: () => void; cancel: () => void };

/** Follows the pointer from the press to the release. Returns how to stop. */
export function follow(press: Point, on: Handlers): () => void {
    let dragging = false;
    const controller = new AbortController();
    const listen = { signal: controller.signal };
    const end = (finish: () => void) => () => {
        controller.abort();
        if (dragging) finish();
    };
    const cancel = end(on.cancel);
    const move = (event: PointerEvent) => {
        const far = Math.hypot(event.clientX - press.clientX, event.clientY - press.clientY) >= START_PX;
        if (!dragging && !far) return;
        if (!dragging) on.start();
        dragging = true;
        on.move(event);
    };
    const key = (event: KeyboardEvent) => {
        if (!dragging || event.key !== 'Escape') return;
        event.preventDefault();
        event.stopPropagation();
        cancel();
    };
    document.addEventListener('pointermove', move, listen);
    document.addEventListener('pointerup', end(on.drop), listen);
    document.addEventListener('pointercancel', cancel, listen);
    document.addEventListener('keydown', key, { ...listen, capture: true });
    return () => controller.abort();
}

/** The copy in the person's hand: a touch larger and higher than the board. */
export function carry(lifted: Lifted, press: Point) {
    const { copy, start } = lifted;
    const by = { x: 0, y: 0 };
    copy.classList.add('transition-shadow', 'duration-200', 'shadow-elev-3');
    const [level, raised] = [{ scale: '1' }, { scale: '1.035' }];
    copy.animate([level, raised], { ...TEMPO.move, fill: 'forwards' });
    return {
        move(event: Point) {
            by.x = event.clientX - press.clientX;
            by.y = event.clientY - press.clientY;
            copy.style.translate = `${by.x}px ${by.y}px`;
        },
        /** Lets go: from here the copy travels by itself. */
        release(): Lifted {
            copy.classList.remove('shadow-elev-3');
            copy.style.translate = 'none';
            copy.animate([raised, level], { ...TEMPO.fold, fill: 'forwards' });
            return { ...lifted, start: new DOMRect(start.x + by.x, start.y + by.y, start.width, start.height) };
        },
    };
}

export type Hand = ReturnType<typeof carry>;

/** The lane under the pointer. */
export function laneAt(board: HTMLElement | null, { clientX, clientY }: Point): number | null {
    for (const lane of board?.querySelectorAll<HTMLElement>('[data-lane]') ?? []) {
        const { left, right, top, bottom } = lane.getBoundingClientRect();
        if (clientX >= left && clientX < right && clientY >= top && clientY < bottom) return Number(lane.dataset.lane);
    }
    return null;
}

export function scrollAlong(board: HTMLElement | null, { clientX }: Point): void {
    if (!board) return;
    const { left, right } = board.getBoundingClientRect();
    if (clientX > right - EDGE_PX) board.scrollLeft += EDGE_STEP_PX;
    else if (clientX < left + EDGE_PX) board.scrollLeft -= EDGE_STEP_PX;
}
