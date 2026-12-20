// A happy-dom window installed as the global DOM, plus React's act() helpers.
import { Window } from 'happy-dom';

const GLOBALS = [
    'HTMLElement',
    'HTMLDialogElement',
    'HTMLFieldSetElement',
    'Node',
    'Event',
    'KeyboardEvent',
    'MouseEvent',
    'PointerEvent',
    'navigator',
    'getComputedStyle',
    'requestAnimationFrame',
    'cancelAnimationFrame',
    'ResizeObserver',
    'MutationObserver',
    'CSS',
];

export function installDom({ media = {} } = {}) {
    const window = new Window({ url: 'https://actaz.test/erp' });
    window.matchMedia = (query) => ({
        matches: Boolean(media[query]),
        media: query,
        addEventListener() {},
        removeEventListener() {},
    });
    globalThis.window = window;
    globalThis.document = window.document;
    for (const key of GLOBALS) {
        if (window[key] !== undefined) {
            Object.defineProperty(globalThis, key, { value: window[key], configurable: true, writable: true });
        }
    }
    globalThis.IS_REACT_ACT_ENVIRONMENT = true;
    return window;
}

export async function mount(element) {
    const React = await import('react');
    const { createRoot } = await import('react-dom/client');
    const container = document.createElement('div');
    document.body.append(container);
    const root = createRoot(container);
    await React.act(async () => root.render(element));
    return {
        container,
        rerender: (next) => React.act(async () => root.render(next)),
        unmount: () => React.act(async () => root.unmount()),
    };
}

export async function act(callback) {
    const React = await import('react');
    await React.act(async () => {
        await callback();
    });
}

export function key(target, key, init = {}) {
    target.dispatchEvent(new window.KeyboardEvent('keydown', { key, bubbles: true, cancelable: true, ...init }));
}
