import assert from 'node:assert/strict';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { Writable } from 'node:stream';
import { before, test } from 'node:test';
import { pathToFileURL } from 'node:url';

import { init } from '@pdfs/lambda-pdf/workers';

import { buildBundle } from '../deploy/aws-pdf/scripts/build.mjs';
import { createLambdaHandler, loadSsmToken, toRequest } from '../deploy/aws-pdf/src/adapter.mjs';
import { engine } from '../deploy/cloudflare-pdf/scripts/engine.mjs';
import { handle } from '../deploy/cloudflare-pdf/src/handler.ts';

const TOKEN = 'segredo-de-teste';
const FOOTER = '<div style="font-size:9px">Página <span class="pageNumber"></span></div>';
const MARGIN = { top: 30, right: 20, bottom: 20, left: 30 };

before(() => init(new WebAssembly.Module(engine())));

/** Captures the metadata and raw bytes written through awslambda.HttpResponseStream. */
function captureStream() {
    const chunks = [];
    let metadata = null;
    const raw = new Writable({
        write(chunk, _encoding, done) {
            chunks.push(Buffer.from(chunk));
            done();
        },
    });
    const httpResponseStream = {
        from(target, meta) {
            metadata = meta;
            return target;
        },
    };
    return {
        raw,
        httpResponseStream,
        result: () => ({
            statusCode: metadata?.statusCode,
            headers: metadata?.headers ?? {},
            body: Buffer.concat(chunks),
        }),
    };
}

/** Builds a Function URL payload format 2.0 event matching what the app sends. */
function urlEvent(html, change = {}) {
    const rawBody =
        change.body ?? JSON.stringify({ title: 'Teste', html, footer: FOOTER, margin: MARGIN, ...change.page });
    const headers = {
        authorization: `Bearer ${TOKEN}`,
        'content-type': 'application/json',
        ...change.headers,
    };
    for (const name of change.without ?? []) {
        delete headers[name];
    }
    const isBase64Encoded = change.base64 === true;
    const body =
        isBase64Encoded && typeof rawBody === 'string' ? Buffer.from(rawBody, 'utf8').toString('base64') : rawBody;
    return {
        version: '2.0',
        routeKey: '$default',
        rawPath: change.path ?? '/render',
        rawQueryString: change.query ?? '',
        headers,
        requestContext: { http: { method: change.method ?? 'POST', path: change.path ?? '/render' } },
        body,
        isBase64Encoded,
    };
}

async function invoke(event, loadToken = () => Promise.resolve(TOKEN)) {
    const capture = captureStream();
    const handler = createLambdaHandler({ handle, loadToken, httpResponseStream: capture.httpResponseStream });
    await handler(event, capture.raw);
    return capture.result();
}

const pageCount = (file) => file.toString('latin1').match(/\/Type \/Page\b(?!s)/g)?.length ?? 0;

await test('renders a valid PDF/A-2b file with the right headers', async () => {
    const res = await invoke(urlEvent('<p>Petição inicial com acentuação: ação, órgão, réu.</p>'));
    assert.equal(res.statusCode, 200);
    assert.equal(res.headers['content-type'], 'application/pdf');
    assert.equal(res.headers['cache-control'], 'no-store');
    const text = res.body.toString('latin1');
    assert.ok(text.startsWith('%PDF-'));
    assert.match(text, /%%EOF\s*$/);
    assert.match(text, /<pdfaid:part>2<\/pdfaid:part>/);
    assert.match(text, /<pdfaid:conformance>B<\/pdfaid:conformance>/);
});

await test('refuses missing, wrong, empty, and unreadable tokens with 401', async () => {
    const noToken = await invoke(urlEvent('<p>Teste</p>', { without: ['authorization'] }));
    assert.equal(noToken.statusCode, 401);
    assert.deepEqual(JSON.parse(noToken.body.toString('utf8')), { error: 'unauthorized' });

    const wrongToken = await invoke(urlEvent('<p>Teste</p>', { headers: { authorization: 'Bearer errado' } }));
    assert.equal(wrongToken.statusCode, 401);

    let reads = 0;
    const loadToken = () => {
        reads += 1;
        return reads === 1 ? Promise.reject(new Error('ssm unreachable')) : Promise.resolve(TOKEN);
    };
    const capture = [captureStream(), captureStream(), captureStream()];
    const from = (stream, meta) => capture.find((one) => one.raw === stream).httpResponseStream.from(stream, meta);
    const handler = createLambdaHandler({ handle, loadToken, httpResponseStream: { from } });
    for (const one of capture) {
        await handler(urlEvent('<p>Teste</p>'), one.raw);
    }
    assert.deepEqual(
        capture.map((one) => one.result().statusCode),
        [401, 200, 200],
        'refuses while the token cannot be read, and recovers at the next request',
    );
    assert.equal(reads, 2, 'a token that was read is kept');

    const emptyToken = await invoke(
        urlEvent('<p>Teste</p>', { headers: { authorization: 'Bearer ' } }),
        () => Promise.resolve('  \n'),
    );
    assert.equal(emptyToken.statusCode, 401);
});

await test('returns 404 for unknown paths and methods, and 422 for bad payloads', async () => {
    assert.equal((await invoke(urlEvent('<p>Teste</p>', { path: '/' }))).statusCode, 404);
    assert.equal((await invoke(urlEvent('<p>Teste</p>', { path: '//evil.example/render' }))).statusCode, 404);
    assert.equal((await invoke(urlEvent('<p>Teste</p>', { method: 'GET', body: undefined }))).statusCode, 404);

    assert.equal((await invoke(urlEvent('', { body: 'not json' }))).statusCode, 422);
    assert.equal((await invoke(urlEvent('', { page: { html: 42 } }))).statusCode, 422);
    assert.equal((await invoke(urlEvent('', { page: { margin: { ...MARGIN, left: 200 } } }))).statusCode, 422);
});

await test('returns 413 when the decoded body exceeds 1 MiB', async () => {
    const overLimit = 'a'.repeat(1024 * 1024 + 1);
    assert.equal((await invoke(urlEvent('', { body: overLimit }))).statusCode, 413);
    assert.equal((await invoke(urlEvent('', { body: overLimit, base64: true }))).statusCode, 413);
});

await test('decodes base64-encoded Function URL event bodies', async () => {
    const res = await invoke(urlEvent('<p>Honorários advocatícios — cláusula 1ª</p>', { base64: true }));
    assert.equal(res.statusCode, 200);
    assert.equal(res.headers['content-type'], 'application/pdf');
    assert.ok(res.body.toString('latin1').startsWith('%PDF-'));
});

await test('streams a large document near the 512 KiB source limit whole', async () => {
    const paragraph = '<p>Cláusula contratual com texto padrão em português para medir a geração de PDF.</p>';
    const repeats = Math.floor((500 * 1024) / Buffer.byteLength(paragraph));
    const body = paragraph.repeat(repeats);
    const html = `<!doctype html><html lang="pt-BR"><body style="font-family:serif">${body}</body></html>`;
    assert.ok(Buffer.byteLength(html) > 495 * 1024 && Buffer.byteLength(html) <= 512 * 1024);

    const res = await invoke(urlEvent(html));
    assert.equal(res.statusCode, 200);
    assert.equal(res.headers['content-type'], 'application/pdf');
    const text = res.body.toString('latin1');
    assert.ok(text.startsWith('%PDF-'));
    assert.match(text, /%%EOF\s*$/);
    assert.ok(pageCount(res.body) > 50, `expected > 50 pages, got ${pageCount(res.body)}`);
});

await test('reads SSM SecureString with decryption and handles missing names', async () => {
    assert.equal(await loadSsmToken(undefined), undefined);
    let sentCommand;
    const token = await loadSsmToken('/actaz/pdf-service/token', () =>
        Promise.resolve({
            SSMClient: class {
                send(command) {
                    sentCommand = command;
                    return Promise.resolve({ Parameter: { Value: 'segredo-ssm\n' } });
                }
            },
            GetParameterCommand: class {
                constructor(input) {
                    this.input = input;
                }
            },
        }),
    );
    assert.equal(token, 'segredo-ssm\n');
    assert.deepEqual(sentCommand.input, { Name: '/actaz/pdf-service/token', WithDecryption: true });

    const req = toRequest({
        rawPath: '/render',
        rawQueryString: 'a=1',
        cookies: ['k=v'],
        requestContext: { http: { method: 'POST' } },
    });
    assert.equal(new URL(req.url).pathname, '/render');
    assert.equal(req.headers.get('cookie'), 'k=v');
});

await test('built bundle loads engine.wasm and answers requests without external files', async () => {
    const temp = mkdtempSync(join(tmpdir(), 'actaz-aws-pdf-'));
    const previous = globalThis.awslambda;
    const previousParam = process.env.PDF_SERVICE_TOKEN_PARAM;
    try {
        buildBundle(temp);
        delete process.env.PDF_SERVICE_TOKEN_PARAM;
        globalThis.awslambda = {
            streamifyResponse: (fn) => fn,
            HttpResponseStream: { from: (stream, meta) => Object.assign(stream, { meta }) },
        };
        const mod = await import(pathToFileURL(join(temp, 'index.mjs')).href);
        const chunks = [];
        const stream = new Writable({
            write(chunk, _enc, done) {
                chunks.push(Buffer.from(chunk));
                done();
            },
        });
        await mod.handler(urlEvent('<p>Teste</p>'), stream);
        assert.equal(stream.meta.statusCode, 401);
        assert.deepEqual(JSON.parse(Buffer.concat(chunks).toString('utf8')), { error: 'unauthorized' });
    } finally {
        globalThis.awslambda = previous;
        if (previousParam !== undefined) {
            process.env.PDF_SERVICE_TOKEN_PARAM = previousParam;
        }
        rmSync(temp, { recursive: true, force: true });
    }
});
