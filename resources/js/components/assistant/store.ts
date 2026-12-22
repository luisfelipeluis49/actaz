/** A tiny external store: one per shell, read with `useSyncExternalStore`. */

export type Store<T> = {
    get: () => T;
    /** Merges the change; nobody is told when nothing changed. */
    set: (change: Partial<T> | ((state: T) => Partial<T>)) => void;
    subscribe: (listener: () => void) => () => void;
};

export function createStore<T extends object>(initial: T): Store<T> {
    let state = initial;
    const listeners = new Set<() => void>();
    return {
        get: () => state,
        set: (change) => {
            const patch = typeof change === 'function' ? change(state) : change;
            const names = Object.keys(patch) as (keyof T)[];
            if (names.every((name) => Object.is(state[name], patch[name]))) return;
            state = { ...state, ...patch };
            listeners.forEach((listener) => listener());
        },
        subscribe: (listener) => {
            listeners.add(listener);
            return () => listeners.delete(listener);
        },
    };
}
