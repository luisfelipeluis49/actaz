// The shared Inertia stand-in, plus what the finance and hours screens use of the router: saves with
// options, `patch` and `reload`. A save is refused while __INERTIA_ERRORS__ is set.
import { createElement } from 'react';

import { Link as Plain, router as shared } from './inertia-stub.mjs';

export * from './inertia-stub.mjs';

const save =
    (method) =>
    (url, data = {}, options = {}) => {
        globalThis.__INERTIA_CALLS__.push([method, url, data]);
        if (globalThis.__INERTIA_ERRORS__) options.onError?.(globalThis.__INERTIA_ERRORS__);
        else options.onSuccess?.({ props: {} });
        options.onFinish?.();
    };

export const router = {
    replaceProp: () => {},
    ...shared,
    post: save('post'),
    put: save('put'),
    patch: save('patch'),
    delete: (url, options) => save('delete')(url, undefined, options),
    reload: () => globalThis.__INERTIA_CALLS__.push(['reload']),
};

/** A link without the options of its visit, which are not attributes of an `<a>`. */
export function Link({ preserveScroll: _scroll, preserveState: _state, replace: _replace, only: _only, ...rest }) {
    return createElement(Plain, rest);
}
