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
    delete: (url) => globalThis.__INERTIA_CALLS__.push(['delete', url]),
};

/** useForm subset supporting both __INERTIA_FORM_ERRORS__ (initial) and __INERTIA_ERRORS__ (submit). */
export function useForm(initial) {
    const [data, setDataState] = useState(initial);
    const [localErrors, setErrors] = useState({});
    const transformRef = useRef((value) => value);
    const errors = { ...globalThis.__INERTIA_FORM_ERRORS__, ...localErrors };
    const setData = (keyOrData, value) =>
        setDataState((prev) => (typeof keyOrData === 'string' ? { ...prev, [keyOrData]: value } : keyOrData));
    const send =
        (method) =>
        (url, options = {}) => {
            globalThis.__INERTIA_CALLS__.push([method, url, transformRef.current(data)]);
            const failure = globalThis.__INERTIA_ERRORS__;
            if (failure) setErrors(failure);
            else options.onSuccess?.();
        };
    return {
        data,
        errors,
        processing: false,
        setData,
        post: send('post'),
        put: send('put'),
        patch: send('patch'),
        delete: send('delete'),
        transform: (fn) => {
            transformRef.current = fn;
        },
        setError: (key, message) =>
            setErrors((prev) => ({ ...prev, ...(typeof key === 'string' ? { [key]: message } : key) })),
        clearErrors: () => setErrors({}),
        reset: () => setDataState(initial),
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
