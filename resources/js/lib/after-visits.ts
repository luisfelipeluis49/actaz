import { router } from '@inertiajs/react';

/** A visit that never ends must not hold the rest of the page. */
const LONGEST_WAIT_MS = 5_000;

let running = 0;
const waiting = new Set<() => void>();

router.on('start', () => {
    running += 1;
});
router.on('finish', () => {
    running = Math.max(0, running - 1);
    if (running === 0) waiting.forEach((goOn) => goOn());
});

/**
 * Waits for the end of the visits of this moment. A save answers with a redirect, and its message ("Salvo", or the
 * errors) waits in the session for the page that follows. Every request writes the whole session, so one that the page
 * sends by itself in between would take the message, and the person would see no answer at all.
 */
export function afterVisits(): Promise<void> {
    if (running === 0) return Promise.resolve();
    return new Promise((resolve) => {
        const goOn = () => {
            clearTimeout(timer);
            waiting.delete(goOn);
            resolve();
        };
        const timer = setTimeout(goOn, LONGEST_WAIT_MS);
        waiting.add(goOn);
    });
}
