import { useSyncExternalStore } from 'react';

/** Often enough for "há 5 min", rare enough to go unnoticed. */
const TICK_MS = 15_000;

const listeners = new Set<() => void>();
let now = new Date();
let timer: ReturnType<typeof setInterval> | undefined;

/** The current time, the same for everyone who reads it within a tick. */
function read(): Date {
    if (Math.abs(Date.now() - now.getTime()) >= TICK_MS) now = new Date();
    return now;
}

function subscribe(listener: () => void): () => void {
    listeners.add(listener);
    timer ??= setInterval(() => listeners.forEach((tell) => tell()), TICK_MS);
    return () => {
        listeners.delete(listener);
        if (listeners.size > 0) return;
        clearInterval(timer);
        timer = undefined;
    };
}

/** One slow clock for every "há 5 min" on screen. It stops when nobody reads it. */
export function useNow(): Date {
    return useSyncExternalStore(subscribe, read, read);
}
