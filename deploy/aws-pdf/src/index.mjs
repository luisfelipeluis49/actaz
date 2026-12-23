import { readFileSync } from 'node:fs';

import { init } from '@pdfs/lambda-pdf/workers';

import { handle } from '../../cloudflare-pdf/src/handler.ts';
import { createLambdaHandler, loadSsmToken } from './adapter.mjs';

init(new WebAssembly.Module(readFileSync(new URL('./engine.wasm', import.meta.url))));

const runtime = globalThis.awslambda;

export const handler = runtime.streamifyResponse(
    createLambdaHandler({
        handle,
        loadToken: () => loadSsmToken(process.env.PDF_SERVICE_TOKEN_PARAM),
        httpResponseStream: runtime.HttpResponseStream,
    }),
);
