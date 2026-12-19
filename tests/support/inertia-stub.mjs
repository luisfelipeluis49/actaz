// Minimal @inertiajs/react stand-in for layout tests: usePage reads globalThis.__INERTIA_PAGE__,
// router calls are recorded in globalThis.__INERTIA_CALLS__, Head renders nothing.
import { createElement } from 'react';

export function setPage(page) {
    globalThis.__INERTIA_PAGE__ = { url: '/erp', props: {}, ...page };
    globalThis.__INERTIA_CALLS__ = [];
}

export function usePage() {
    return globalThis.__INERTIA_PAGE__;
}

export const router = {
    post: (url) => globalThis.__INERTIA_CALLS__.push(['post', url]),
    visit: (url) => globalThis.__INERTIA_CALLS__.push(['visit', url]),
};

export function Head() {
    return null;
}

export function Link({ href, children, ...rest }) {
    return createElement('a', { href, ...rest }, children);
}

export function Form({ action, method, children, ...rest }) {
    return createElement('form', { action, method, ...rest }, children);
}
