import { init } from '@pdfs/lambda-pdf/workers';

// @ts-expect-error Wrangler turns this import into a compiled WebAssembly.Module.
import engine from '../build/engine.wasm';
import { handle } from './handler.ts';

init(engine);

export default { fetch: handle };
