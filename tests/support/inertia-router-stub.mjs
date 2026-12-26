// @inertiajs/react stand-in for page tests that submit data. Same usePage/Head/Link as
// inertia-stub.mjs, but every router call is recorded as [method, url, data] in
// globalThis.__INERTIA_CALLS__, and its options (onSuccess, onError, …) in __INERTIA_OPTIONS__,
// so a test can play the server's answer back.
import { on } from './inertia-stub.mjs';

export { Form, Head, Link, setPage, usePage } from './inertia-stub.mjs';

function record(method, url, data, options = {}) {
    globalThis.__INERTIA_CALLS__.push([method, url, data]);
    globalThis.__INERTIA_OPTIONS__ = options;
}

export const router = {
    replaceProp: () => {},
    on,
    visit: (url) => globalThis.__INERTIA_CALLS__.push(['visit', url]),
    post: (url, data = {}, options) => record('post', url, data, options),
    patch: (url, data = {}, options) => record('patch', url, data, options),
    delete: (url, options) => record('delete', url, undefined, options),
};
