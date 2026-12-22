/** When the assistant asks the server something without being told to. */
import { useCallback, useEffect, useRef, useSyncExternalStore } from 'react';

import { isApplePlatform } from '../ui/keyboard';
import { useAssistantState, useLink } from './context';
import { isActive } from './runFacts';

export const POLL_MS = 2000;
/** The shell's own work comes first; the assistant loads once the browser has nothing to do. */
const IDLE_MS = 1500;

function watchVisibility(listener: () => void) {
    document.addEventListener('visibilitychange', listener);
    return () => document.removeEventListener('visibilitychange', listener);
}

const isVisible = () => document.visibilityState !== 'hidden';

export const useVisible = () => useSyncExternalStore(watchVisibility, isVisible, () => true);

function whenIdle(work: () => void): () => void {
    if (typeof window.requestIdleCallback !== 'function') {
        const timer = setTimeout(work, 200);
        return () => clearTimeout(timer);
    }
    const handle = window.requestIdleCallback(work, { timeout: IDLE_MS });
    return () => window.cancelIdleCallback(handle);
}

/** Runs `work` when `value` turns true, not when it starts that way. */
function useOnRise(value: boolean, work: () => void) {
    const before = useRef(value);
    useEffect(() => {
        const rose = value && !before.current;
        before.current = value;
        if (rose) work();
    }, [value, work]);
}

/**
 * Loads once, then again whenever the person comes back to the tab or opens the panel. Where the
 * tasks are what the person came for, the first time does not wait either.
 */
export function useFreshData(shown: boolean): void {
    const { actions, available } = useLink();
    const visible = useVisible();
    const awaited = useRef(shown);
    const refresh = useCallback(() => {
        if (available) void actions.refresh();
    }, [actions, available]);
    useEffect(() => {
        if (!isVisible()) return undefined;
        return awaited.current ? refresh() : whenIdle(refresh);
    }, [refresh]);
    useOnRise(visible, refresh);
    useOnRise(shown, refresh);
}

/** Follows the running tasks, beat by beat: the next question waits for the last answer. */
export function useFollowing(): void {
    const { actions, available } = useLink();
    const visible = useVisible();
    const active = useAssistantState((state) => state.trouble === null && state.runs.some(isActive));
    useEffect(() => {
        if (!available || !active || !visible) return undefined;
        let timer: ReturnType<typeof setTimeout> | undefined;
        let stopped = false;
        const beat = () => {
            timer = setTimeout(() => {
                void actions.follow().then(() => {
                    if (!stopped) beat();
                });
            }, POLL_MS);
        };
        beat();
        return () => {
            stopped = true;
            clearTimeout(timer);
        };
    }, [actions, available, active, visible]);
}

/** Ctrl J, or ⌘ J on Apple platforms, from anywhere on the page. */
export function useShortcut(toggle: () => void, enabled: boolean): void {
    useEffect(() => {
        if (!enabled) return undefined;
        const onKey = (event: KeyboardEvent) => {
            const command = isApplePlatform() ? event.metaKey : event.ctrlKey;
            if (!command || event.shiftKey || event.altKey || event.key.toLowerCase() !== 'j') return;
            event.preventDefault();
            toggle();
        };
        document.addEventListener('keydown', onKey);
        return () => document.removeEventListener('keydown', onKey);
    }, [toggle, enabled]);
}
