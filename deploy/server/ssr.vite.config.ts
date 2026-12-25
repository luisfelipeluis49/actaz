// Builds the SSR bundle for a server: `vp build --ssr --config deploy/server/ssr.vite.config.ts` (see package.sh).
// The packages are inside, so the server needs no `node_modules`, and the renderer answers only its own machine.
import { defineConfig, mergeConfig } from 'vite-plus';

import base from '../../vite.config';

const everywhere = 'host = "0.0.0.0"';

// Inertia gives no setting for the address from outside. package.sh refuses a bundle that still listens everywhere.
const listenLocally = {
    name: 'actaz-listen-locally',
    transform(code: string, id: string) {
        return id.includes('@inertiajs/core') && code.includes(everywhere)
            ? { code: code.replace(everywhere, 'host = "127.0.0.1"'), map: null }
            : undefined;
    },
};

export default mergeConfig(
    base,
    defineConfig({ plugins: [listenLocally], ssr: { noExternal: true }, build: { sourcemap: false } }),
);
