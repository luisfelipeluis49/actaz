import { useSyncExternalStore } from 'react';

/** The next index for roving focus in a one-dimensional list (tabs, toolbars, listboxes). */
export function nextRovingIndex(
    key: string,
    current: number,
    count: number,
    orientation: 'horizontal' | 'vertical' = 'horizontal',
): number | null {
    if (count === 0) return null;
    const forward = orientation === 'horizontal' ? 'ArrowRight' : 'ArrowDown';
    const backward = orientation === 'horizontal' ? 'ArrowLeft' : 'ArrowUp';
    if (key === forward) return (current + 1) % count;
    if (key === backward) return (current - 1 + count) % count;
    if (key === 'Home') return 0;
    if (key === 'End') return count - 1;
    return null;
}

type PlatformNavigator = {
    userAgentData?: { platform?: string };
    platform?: string;
    userAgent?: string;
    maxTouchPoints?: number;
};

const APPLE_PLATFORM = /mac|iphone|ipad|ipod|ios/i;

/**
 * True on macOS, iOS and iPadOS (the platforms whose command key is ⌘). Prefers the modern
 * `userAgentData.platform`, then `navigator.platform`, then the user agent. iPadOS 13+ reports
 * itself as "MacIntel", which this treats as Apple too. Without a `navigator` (SSR) it is false.
 */
export function isApplePlatform(nav: PlatformNavigator | undefined = globalThis.navigator): boolean {
    if (!nav) return false;
    const hints = [nav.userAgentData?.platform, nav.platform, nav.userAgent];
    const known = hints.find((hint) => Boolean(hint));
    return known ? APPLE_PLATFORM.test(known) : false;
}

export type CommandShortcutHint = {
    /** Key caps to draw, e.g. `['⌘', 'K']` or `['Ctrl', 'K']`. */
    label: [string, string];
    /** Value for `aria-keyshortcuts`. */
    aria: 'Meta+K' | 'Control+K';
};

/** The command-menu shortcut as this OS names it. */
export function commandShortcut(apple: boolean = isApplePlatform()): CommandShortcutHint {
    return apple ? { label: ['⌘', 'K'], aria: 'Meta+K' } : { label: ['Ctrl', 'K'], aria: 'Control+K' };
}

const NO_OP_SUBSCRIBE = () => () => undefined;

/**
 * The shortcut hint for the current OS. The server and the first client render use the non-Apple
 * default, then it switches after hydration, so there is no mismatch.
 */
export function useCommandShortcut(): CommandShortcutHint {
    const apple = useSyncExternalStore(
        NO_OP_SUBSCRIBE,
        () => isApplePlatform(),
        () => false,
    );
    return commandShortcut(apple);
}
