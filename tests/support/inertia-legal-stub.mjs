// inertia-stub.mjs with a `router` that records each visit as [method, url, data, options] in
// globalThis.__INERTIA_CALLS__, so a test can read the options and play the server's answer back.
import { on } from './inertia-stub.mjs';

export * from './inertia-stub.mjs';

const record = (method, url, data, options) => globalThis.__INERTIA_CALLS__.push([method, url, data, options]);

export const router = {
    replaceProp: () => {},
    on,
    get: (url, data, options) => record('get', url, data, options),
    post: (url, data = {}, options = {}) => record('post', url, data, options),
    put: (url, data = {}, options = {}) => record('put', url, data, options),
    delete: (url, options = {}) => record('delete', url, undefined, options),
};
