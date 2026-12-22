import { act, installDom } from './dom.mjs';

export const flush = () => act(() => new Promise((resolve) => setTimeout(resolve, 0)));

/** A page that can animate: boxes have a size and every animation waits for `finish`. */
export function installMovingDom({ reduced = false } = {}) {
    const window = installDom({ media: { '(prefers-reduced-motion: reduce)': reduced } });
    const running = [];
    window.document.getAnimations = () => [];
    window.HTMLElement.prototype.getBoundingClientRect = () => ({
        left: 10,
        top: 10,
        right: 110,
        bottom: 50,
        width: 100,
        height: 40,
        x: 10,
        y: 10,
    });
    Object.defineProperty(window.HTMLElement.prototype, 'offsetHeight', { get: () => 40, configurable: true });
    Object.defineProperty(window.HTMLElement.prototype, 'offsetWidth', { get: () => 100, configurable: true });
    window.Element.prototype.animate = function animate(frames, options) {
        let end;
        const finished = new Promise((resolve) => (end = resolve));
        const animation = { target: this, frames, options, finished, cancelled: false };
        animation.cancel = () => ((animation.cancelled = true), end());
        animation.finish = end;
        running.push(animation);
        return animation;
    };
    return { running, finish: () => (running.splice(0).forEach((a) => a.finish()), flush()) };
}
