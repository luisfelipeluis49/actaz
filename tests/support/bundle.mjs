// Bundles TypeScript/TSX sources from resources/js into ESM that `node --test` can import,
// with React kept external (one copy shared with the test). Each test file passes its own
// output name, so parallel test processes never write the same directory.
import { mkdir } from 'node:fs/promises';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { rolldown } from 'vite/rolldown';

const root = fileURLToPath(new URL('../../', import.meta.url));

/** `alias` maps bare imports to files under the repo root (e.g. a stub for `@inertiajs/react`). */
export async function bundle(entry, name, alias = {}) {
    const dir = `${root}node_modules/.cache/ui-tests/${name}`;
    await mkdir(dir, { recursive: true });
    const build = await rolldown({
        input: `${root}${entry}`,
        external: [/^react(\/|$)/, /^react-dom(\/|$)/],
        platform: 'browser',
        resolve: { alias: Object.fromEntries(Object.entries(alias).map(([from, to]) => [from, `${root}${to}`])) },
        // Stylesheets are irrelevant to DOM tests (Vite handles them in the real build).
        moduleTypes: { '.css': 'empty' },
        logLevel: 'silent',
        transform: { jsx: { runtime: 'automatic' } },
    });
    await build.write({ dir, format: 'esm', entryFileNames: 'index.mjs' });
    await build.close();
    return import(`${pathToFileURL(`${dir}/index.mjs`).href}?t=${Date.now()}`);
}

export function readRepoFile(path) {
    return new URL(`../../${path}`, import.meta.url);
}
