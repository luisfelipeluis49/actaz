// The Inertia stand-in for pages that visit through `router`: it also records what each visit carries
// (["patch", url, data]) and then answers it, as a server that accepts everything would. With an array
// in globalThis.__INERTIA_HELD__ the answers wait there: call one, with `{ errors }` to refuse.
import { on } from './inertia-stub.mjs';

export * from './inertia-stub.mjs';

const answerTo =
    (options) =>
    ({ errors } = {}) => {
        if (errors) options.onError?.(errors);
        else options.onSuccess?.();
        options.onFinish?.({ completed: true, cancelled: false, interrupted: false });
    };

const visit =
    (method) =>
    (url, data = {}, options = {}) => {
        globalThis.__INERTIA_CALLS__.push([method, url, data]);
        options.onStart?.();
        const held = globalThis.__INERTIA_HELD__;
        if (held) held.push(answerTo(options));
        else answerTo(options)();
    };

export const router = {
    replaceProp: () => {},
    on,
    get: visit('get'),
    post: visit('post'),
    put: visit('put'),
    patch: visit('patch'),
    delete: (url, options) => visit('delete')(url, undefined, options),
};
