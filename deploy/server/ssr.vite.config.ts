// Builds the SSR bundle with its packages inside, so a server needs no `node_modules`:
// `vp build --ssr --config deploy/server/ssr.vite.config.ts` (see package.sh).
import { defineConfig, mergeConfig } from 'vite-plus';

import base from '../../vite.config';

export default mergeConfig(base, defineConfig({ ssr: { noExternal: true }, build: { sourcemap: false } }));
