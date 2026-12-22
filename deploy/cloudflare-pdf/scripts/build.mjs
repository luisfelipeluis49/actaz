// Wrangler runs this before `dev` and `deploy`.
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

import { engine } from './engine.mjs';

const build = join(import.meta.dirname, '../build');
mkdirSync(build, { recursive: true });
writeFileSync(join(build, 'engine.wasm'), engine());
