/**
 * One tempo for every movement in the ERP (#391): surfaces, rows and labels run on these springs, so
 * the whole screen behaves like one material. The kit animates with the Web Animations API and never
 * keeps React waiting: the DOM is always in its final state, what enters is animated in place, and
 * what leaves is an inert copy (copies.ts). Rules and examples: docs/design/design-system.md.
 */

type Spring = { omega: number; zeta: number };
export type Timing = { duration: number; easing: string };

const SAMPLES = 36;

/** Where a spring released at 0 towards 1 is after `t` seconds. */
function springAt({ omega, zeta }: Spring, t: number): number {
    if (zeta >= 1) return 1 - Math.exp(-omega * t) * (1 + omega * t);
    const damped = omega * Math.sqrt(1 - zeta * zeta);
    const swing = Math.cos(damped * t) + ((zeta * omega) / damped) * Math.sin(damped * t);
    return 1 - Math.exp(-zeta * omega * t) * swing;
}

/** The spring as a CSS `linear()` easing, played until it has settled. */
function timingOf(spring: Spring): Timing {
    const settle = (spring.zeta >= 1 ? 8 : 6.2 / spring.zeta) / spring.omega;
    const points = Array.from({ length: SAMPLES + 1 }, (_, i) =>
        i === SAMPLES ? '1' : springAt(spring, (settle * i) / SAMPLES).toFixed(4),
    );
    return { duration: Math.round(settle * 1000), easing: `linear(${points.join(', ')})` };
}

export const TEMPO = {
    /** A surface growing out of its control: a touch past its size, then settled. */
    surface: timingOf({ omega: 15, zeta: 0.82 }),
    /** The same surface going back in: quicker, and it never overshoots. */
    fold: timingOf({ omega: 26, zeta: 1 }),
    /** Things that change place or size where they are: rows, thumbs, panels. */
    move: timingOf({ omega: 20, zeta: 0.9 }),
} satisfies Record<string, Timing>;

/** Content coming into focus, and content going. */
export const FADE_IN: Timing = { duration: 300, easing: 'cubic-bezier(0.22, 1, 0.36, 1)' };
export const FADE_OUT: Timing = { duration: 130, easing: 'cubic-bezier(0.4, 0, 1, 1)' };

/**
 * Whether movement may run: a real browser, a visible page and no reduced-motion preference.
 * `getAnimations` is missing from the test DOM, so tests always see the final state at once.
 */
export function canAnimate(): boolean {
    if (typeof document === 'undefined' || typeof document.getAnimations !== 'function') return false;
    if (document.visibilityState !== 'visible') return false;
    return !window.matchMedia('(prefers-reduced-motion: reduce)').matches;
}

export const px = (value: number) => `${value}px`;

/** Runs `done` once every animation has ended or was cancelled. */
export function whenDone(animations: Animation[], done: () => void): void {
    void Promise.allSettled(animations.map((animation) => animation.finished)).then(done);
}
