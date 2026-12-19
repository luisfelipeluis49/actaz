// Minimal @inertiajs/react stand-in for layout tests: usePage reads globalThis.__INERTIA_PAGE__,
// router calls are recorded in globalThis.__INERTIA_CALLS__, Head renders nothing.
import { createElement, useRef, useState } from 'react';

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

/** useForm subset: data/setData/errors/processing, transform() and put() recording the payload. */
export function useForm(initial) {
    const [data, setState] = useState(initial);
    const transformer = useRef((value) => value);
    const errors = globalThis.__INERTIA_FORM_ERRORS__ ?? {};
    const setData = (key, value) => setState((current) => ({ ...current, [key]: value }));
    const send = (method) => (url) => globalThis.__INERTIA_CALLS__.push([method, url, transformer.current(data)]);
    return {
        data,
        setData,
        errors,
        processing: false,
        transform: (callback) => {
            transformer.current = callback;
        },
        put: send('put'),
        post: send('post'),
    };
}

export function Head() {
    return null;
}

export function Link({ href, children, ...rest }) {
    return createElement('a', { href, ...rest }, children);
}

export function Form({ action, method, children, ...rest }) {
    return createElement('form', { action, method, ...rest }, children);
}

// useForm: real React state for data/errors; post() records [method, url, payload] in __INERTIA_CALLS__
// and, when globalThis.__INERTIA_ERRORS__ is set, reports those errors instead of succeeding.
export function useForm(initial) {
    const [data, setDataState] = useState(initial);
    const [errors, setErrors] = useState({});
    const transformRef = useRef((value) => value);
    const setData = (keyOrData, value) =>
        setDataState((prev) => (typeof keyOrData === 'string' ? { ...prev, [keyOrData]: value } : keyOrData));
    const post = (url, options = {}) => {
        globalThis.__INERTIA_CALLS__.push(['post', url, transformRef.current(data)]);
        const failure = globalThis.__INERTIA_ERRORS__;
        if (failure) setErrors(failure);
        else options.onSuccess?.();
    };
    return {
        data,
        errors,
        processing: false,
        setData,
        post,
        transform: (fn) => {
            transformRef.current = fn;
        },
        setError: (key, message) =>
            setErrors((prev) => ({ ...prev, ...(typeof key === 'string' ? { [key]: message } : key) })),
        clearErrors: () => setErrors({}),
        reset: () => setDataState(initial),
    };
}
