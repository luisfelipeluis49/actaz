// Minimal @inertiajs/react stand-in for layout tests: usePage reads globalThis.__INERTIA_PAGE__,
// router calls are recorded in globalThis.__INERTIA_CALLS__ (the options of the last `get` in
// __INERTIA_OPTIONS__ and the data and options of the last `post` in __INERTIA_DATA__ and __INERTIA_POST_OPTIONS__), Head renders nothing. As in the real
// router, `on` listens to `inertia:<name>` events on the document, which a test can dispatch.
import { createElement, useRef, useState } from 'react';

export function setPage(page) {
    globalThis.__INERTIA_PAGE__ = { url: '/erp', props: {}, ...page };
    globalThis.__INERTIA_CALLS__ = [];
}

export function usePage() {
    return globalThis.__INERTIA_PAGE__;
}

export function on(name, listener) {
    const { document } = globalThis;
    document.addEventListener(`inertia:${name}`, listener);
    return () => document.removeEventListener(`inertia:${name}`, listener);
}

export const router = {
    replaceProp: (name, value) => {
        const page = globalThis.__INERTIA_PAGE__;
        globalThis.__INERTIA_PAGE__ = { ...page, props: { ...page.props, [name]: value } };
    },
    on,
    get: (url, data, options) => {
        globalThis.__INERTIA_CALLS__.push(['get', url, data]);
        globalThis.__INERTIA_OPTIONS__ = options;
    },
    post: (url, data, options) => {
        globalThis.__INERTIA_DATA__ = data;
        globalThis.__INERTIA_POST_OPTIONS__ = options;
        globalThis.__INERTIA_CALLS__.push(['post', url]);
    },
    put: (url, data) => globalThis.__INERTIA_CALLS__.push(['put', url, data]),
    visit: (url) => globalThis.__INERTIA_CALLS__.push(['visit', url]),
    replace: (params) => globalThis.__INERTIA_CALLS__.push(['replace', params]),
    delete: (url, options) => {
        globalThis.__INERTIA_DELETE_OPTIONS__ = options;
        globalThis.__INERTIA_CALLS__.push(['delete', url]);
    },
    reload: (options) => {
        globalThis.__INERTIA_RELOAD_OPTIONS__ = options;
        globalThis.__INERTIA_CALLS__.push(['reload']);
    },
};

/** useForm subset supporting both __INERTIA_FORM_ERRORS__ (initial) and __INERTIA_ERRORS__ (submit). */
export function useForm(initial) {
    const [data, setDataState] = useState(initial);
    const [localErrors, setErrors] = useState({});
    const transformRef = useRef((value) => value);
    const errors = { ...globalThis.__INERTIA_FORM_ERRORS__, ...localErrors };
    const setData = (keyOrData, value) =>
        setDataState((prev) => {
            if (typeof keyOrData === 'string') return { ...prev, [keyOrData]: value };
            return typeof keyOrData === 'function' ? keyOrData(prev) : keyOrData;
        });
    const send =
        (method) =>
        (url, options = {}) => {
            globalThis.__INERTIA_CALLS__.push([method, url, transformRef.current(data)]);
            const failure = globalThis.__INERTIA_ERRORS__;
            globalThis.__INERTIA_FORM_OPTIONS__ = options;
            if (failure) setErrors(failure);
            else options.onSuccess?.();
        };
    return {
        data,
        errors,
        // A test sets __INERTIA_PROCESSING__ to render a form that is being sent.
        processing: Boolean(globalThis.__INERTIA_PROCESSING__),
        setData,
        get: send('get'),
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

/** A JSON request: recorded, and answered at once with globalThis.__HTTP__[`${method} ${url}`]. A number is an error. */
export function useHttp(initial) {
    const form = useForm(initial);
    const send =
        (method) =>
        async (url, options = {}) => {
            globalThis.__INERTIA_CALLS__.push([method, url, form.data]);
            const answer = globalThis.__HTTP__?.[`${method} ${url}`];
            if (typeof answer === 'number') options.onHttpException?.({ status: answer, data: '{}' });
            else if (answer !== undefined) options.onSuccess?.(answer);
        };
    const resetAndClearErrors = () => {
        form.reset();
        form.clearErrors();
    };
    return { ...form, resetAndClearErrors, get: send('get'), post: send('post'), delete: send('delete') };
}

/** <Form>: function children get `{ errors, processing }`, with errors from __INERTIA_FORM_ERRORS__. */
export function Form({ action, method, children, ...rest }) {
    const errors = globalThis.__INERTIA_FORM_ERRORS__ ?? {};
    const body = typeof children === 'function' ? children({ errors, processing: false }) : children;
    return createElement('form', { action, method, ...rest }, body);
}
