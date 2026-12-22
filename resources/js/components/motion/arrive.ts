import { canAnimate, FADE_IN } from './tempo';

/** Content that takes the place of other content where it stands: a tab's panel, a step, a preview. */
export function arrive(element: HTMLElement): void {
    if (!canAnimate()) return;
    element.animate(
        [
            { opacity: 0, transform: 'translateY(8px)' },
            { opacity: 1, transform: 'none' },
        ],
        FADE_IN,
    );
}
