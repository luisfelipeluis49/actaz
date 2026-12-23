import { cpSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { createRequire, stripTypeScriptTypes } from 'node:module';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

import { engine } from '../../cloudflare-pdf/scripts/engine.mjs';

const ROOT = join(import.meta.dirname, '..');
const DEFAULT_OUT = join(ROOT, 'build/bundle');
const HANDLER_IMPORT = '../../cloudflare-pdf/src/handler.ts';

/** Builds the self-contained Lambda bundle directory (plain ESM + verified engine.wasm). */
export function buildBundle(outDir = DEFAULT_OUT) {
    rmSync(outDir, { recursive: true, force: true });
    mkdirSync(outDir, { recursive: true });

    writeFileSync(join(outDir, 'package.json'), `${JSON.stringify({ type: 'module' }, null, 4)}\n`);
    writeFileSync(join(outDir, 'engine.wasm'), engine());
    cpSync(join(ROOT, 'src/adapter.mjs'), join(outDir, 'adapter.mjs'));
    writeHandler(outDir);
    writeIndex(outDir);
    copyLambdaPdf(outDir);
    return outDir;
}

function writeHandler(outDir) {
    const source = readFileSync(join(ROOT, '../cloudflare-pdf/src/handler.ts'), 'utf8');
    writeFileSync(join(outDir, 'handler.mjs'), stripTypeScriptTypes(source));
}

function writeIndex(outDir) {
    const source = readFileSync(join(ROOT, 'src/index.mjs'), 'utf8');
    if (!source.includes(HANDLER_IMPORT)) {
        throw new Error(`Expected ${HANDLER_IMPORT} import in src/index.mjs`);
    }
    writeFileSync(join(outDir, 'index.mjs'), source.replace(HANDLER_IMPORT, './handler.mjs'));
}

function copyLambdaPdf(outDir) {
    const pkgDir = dirname(createRequire(import.meta.url).resolve('@pdfs/lambda-pdf'));
    const targetDir = join(outDir, 'node_modules/@pdfs/lambda-pdf');
    mkdirSync(join(targetDir, '_wasm'), { recursive: true });
    mkdirSync(join(targetDir, 'src'), { recursive: true });

    for (const file of ['package.json', 'workers.js', '_wasm/lambda_pdf_wasm_runtime.mjs']) {
        cpSync(join(pkgDir, file), join(targetDir, file));
    }
    for (const name of readdirSync(join(pkgDir, 'src'))) {
        if (name.endsWith('.js')) {
            cpSync(join(pkgDir, 'src', name), join(targetDir, 'src', name));
        }
    }
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
    buildBundle();
}
