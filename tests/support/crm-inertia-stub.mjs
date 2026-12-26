// The @inertiajs/react stand-in of the CRM screens: everything of inertia-stub.mjs, plus visits the
// test answers itself. Each visit is recorded in globalThis.__INERTIA_VISITS__ as
// { method, url, data, options }: call options.onSuccess() or options.onError({…}) to answer it.
import { useRef, useState } from 'react';

import { setPage as setBasePage } from './inertia-stub.mjs';

export * from './inertia-stub.mjs';

export function setPage(page) {
    setBasePage({ flash: {}, ...page });
    globalThis.__INERTIA_VISITS__ = [];
}

const visits = () => globalThis.__INERTIA_VISITS__;
const withData =
    (method) =>
    (url, data = {}, options = {}) =>
        void visits().push({ method, url, data, options });

export const router = {
    replaceProp: () => {},
    get: withData('get'),
    post: withData('post'),
    put: withData('put'),
    patch: withData('patch'),
    delete: (url, options = {}) => void visits().push({ method: 'delete', url, data: options.data ?? {}, options }),
    visit: (url, options = {}) =>
        void visits().push({ method: options.method ?? 'get', url, data: options.data ?? {}, options }),
    reload: (options = {}) => void visits().push({ method: 'get', url: 'reload', data: options.data ?? {}, options }),
    on: (name, listener) => {
        document.addEventListener(`inertia:${name}`, listener);
        return () => document.removeEventListener(`inertia:${name}`, listener);
    },
};

/** The last visit, answered. `answer`: 'onSuccess', 'onError'… */
export function answerVisit(answer, ...values) {
    const visit = visits().at(-1);
    const result = visit.options[answer]?.(...values);
    visit.options.onFinish?.(visit);
    return result;
}

function useFields(initial) {
    const [data, setAll] = useState(initial);
    const [errors, setErrors] = useState({});
    const [processing, setProcessing] = useState(false);
    const transform = useRef((value) => value);
    const setData = (field, value) =>
        setAll((last) => {
            if (typeof field === 'function') return field(last);
            return typeof field === 'string' ? { ...last, [field]: value } : field;
        });
    const clearErrors = () => setErrors({});
    const reset = () => setAll(initial);
    return { data, setData, errors, setErrors, clearErrors, reset, processing, setProcessing, transform };
}

function visitOf(fields, method, url, options) {
    const data = fields.transform.current(fields.data);
    const answers = {
        onSuccess: (...values) => {
            fields.clearErrors();
            return options.onSuccess?.(...values);
        },
        onError: (errors) => {
            fields.setErrors(errors);
            return options.onError?.(errors);
        },
        onFinish: (...values) => {
            fields.setProcessing(false);
            return options.onFinish?.(...values);
        },
    };
    fields.setProcessing(true);
    visits().push({ method, url, data, options: { ...options, ...answers } });
}

/** Unlike the shared stub, a submitted form waits for the test to answer. */
export function useForm(initial) {
    const fields = useFields(initial);
    const send =
        (method) =>
        (url, options = {}) =>
            visitOf(fields, method, url, options);
    return {
        data: fields.data,
        setData: fields.setData,
        errors: fields.errors,
        hasErrors: Object.keys(fields.errors).length > 0,
        processing: fields.processing,
        isDirty: JSON.stringify(fields.data) !== JSON.stringify(initial),
        setError: (field, message) =>
            fields.setErrors((last) => ({ ...last, ...(typeof field === 'string' ? { [field]: message } : field) })),
        clearErrors: fields.clearErrors,
        reset: fields.reset,
        resetAndClearErrors: () => {
            fields.reset();
            fields.clearErrors();
        },
        setDefaults: () => undefined,
        transform: (change) => {
            fields.transform.current = change;
        },
        submit: (method, url, options) => send(method)(url, options),
        get: send('get'),
        post: send('post'),
        put: send('put'),
        patch: send('patch'),
        delete: send('delete'),
    };
}

/** JSON requests answer at once with globalThis.__HTTP__[`${method} ${url}`]. */
export function useHttp(initial = {}) {
    const fields = useFields(initial);
    const send =
        (method) =>
        async (url, options = {}) => {
            globalThis.__INERTIA_CALLS__.push([method, url, fields.data]);
            const answer = globalThis.__HTTP__?.[`${method} ${url}`];
            if (answer !== undefined) options.onSuccess?.(answer);
            options.onFinish?.();
        };
    return {
        ...fields,
        processing: false,
        resetAndClearErrors: () => {
            fields.reset();
            fields.clearErrors();
        },
        submit: (method, url, options) => send(method)(url, options),
        get: send('get'),
        post: send('post'),
        delete: send('delete'),
    };
}
