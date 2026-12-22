import { flushSync } from 'react-dom';

import { canAnimate } from './tempo';

/**
 * Runs a state change that repaints the whole screen, such as the theme, as one dissolve from the
 * old look to the new one. Without view transitions the change is applied directly.
 */
export function dissolve(change: () => void): void {
    if (!canAnimate() || typeof document.startViewTransition !== 'function') return change();
    const { ready, finished } = document.startViewTransition(() => flushSync(change));
    ready.catch(() => undefined);
    finished.catch(() => undefined);
}
