// The WebAssembly engine of @pdfs/lambda-pdf, taken from the copy embedded in the package's JavaScript.
// The package's own .wasm file does not start: publishing renamed its imports (lambda-pdf#15).
// The hash covers this file only; package-lock.json covers the JavaScript around it, so install with `npm ci`.
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { dirname, join } from 'node:path';
import { inflateRawSync } from 'node:zlib';

// Version 0.8.7. An upgrade needs a new hash, and the PDF/A check described in README.md.
const SHA256 = '65f697b083033502ccc6a138362d5ba3ff3ad94724afeae0889d566d96eb2ea1';

export function engine() {
    const packageDir = dirname(createRequire(import.meta.url).resolve('@pdfs/lambda-pdf'));
    const source = readFileSync(join(packageDir, '_wasm/lambda_pdf_wasm.mjs'), 'utf8');
    const list = source.slice(source.indexOf('const __WASM_GZ_B64_CHUNKS = ['));
    const chunks = [...list.slice(0, list.indexOf('];')).matchAll(/"([A-Za-z0-9+/=]+)"/g)].map((match) => match[1]);
    const wasm = inflateRawSync(Buffer.from(chunks.join(''), 'base64'));
    const hash = createHash('sha256').update(wasm).digest('hex');
    if (hash !== SHA256) {
        throw new Error(`Unexpected PDF engine ${hash}`);
    }
    return wasm;
}
