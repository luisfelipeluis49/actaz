import { canAnimate, TEMPO } from '../motion';

const FLAT = { backgroundColor: 'transparent', boxShadow: 'none', zIndex: 2 };
const RAISED = {
    backgroundColor: 'var(--ax-surface)',
    boxShadow: '0 9px 14px -11px rgb(16 35 29 / 0.4), 0 -9px 14px -11px rgb(16 35 29 / 0.4)',
    zIndex: 2,
};

/** Two rows that change places cross each other: the one in hand passes over, so no text shows through. */
export function passOver(row: HTMLElement | null): void {
    if (!row || !canAnimate()) return;
    const steps = [FLAT, { ...RAISED, offset: 0.08 }, { ...RAISED, offset: 0.72 }, FLAT];
    row.animate(steps, { duration: TEMPO.move.duration, easing: 'linear' });
}
