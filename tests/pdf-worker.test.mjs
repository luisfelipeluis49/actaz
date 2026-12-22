import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { before, test } from 'node:test';
import { inflateSync } from 'node:zlib';

import { init } from '@pdfs/lambda-pdf/workers';

import { engine } from '../deploy/cloudflare-pdf/scripts/engine.mjs';
import { handle } from '../deploy/cloudflare-pdf/src/handler.ts';

const TOKEN = 'segredo-de-teste';
const FOOTER = '<div style="font-size:9px">Página <span class="pageNumber"></span></div>';
const MARGIN = { top: 30, right: 20, bottom: 20, left: 30 };

before(() => init(new WebAssembly.Module(engine())));

/** Sends a request as the app does. `change` replaces parts of it. */
function send(html, change = {}) {
    const body =
        change.body ?? JSON.stringify({ title: 'Teste', html, footer: FOOTER, margin: MARGIN, ...change.page });
    const headers = {
        authorization: `Bearer ${TOKEN}`,
        'content-length': String(Buffer.byteLength(body)),
        ...change.headers,
    };
    for (const name of change.without ?? []) {
        delete headers[name];
    }
    const request = new Request(change.url ?? 'https://pdf.test/render', { method: 'POST', headers, body });
    return handle(request, change.env ?? { PDF_SERVICE_TOKEN: TOKEN });
}

async function draw(content) {
    const response = await send(
        `<!doctype html><html lang="pt-BR"><body style="font-family:serif">${content}</body></html>`,
    );
    assert.equal(response.status, 200);
    return Buffer.from(await response.arrayBuffer());
}

const pageCount = (file) => file.toString('latin1').match(/\/Type \/Page\b(?!s)/g).length;

/** Glyph codes of every text the file draws. Code 0 is the empty box that PDF/A forbids. */
function glyphs(file) {
    const codes = [];
    for (let at = file.indexOf('stream\n'); at !== -1; at = file.indexOf('stream\n', at + 7)) {
        let content;
        try {
            content = inflateSync(file.subarray(at + 7), { finishFlush: 2 }).toString('latin1');
        } catch {
            continue;
        }
        for (const [, text] of content.matchAll(/<([0-9A-F]+)> ?Tj/g)) {
            codes.push(...text.match(/.{4}/g));
        }
    }
    return codes;
}

await test('only the app gets in', async () => {
    const refused = {
        'no token': { without: ['authorization'] },
        'wrong token': { headers: { authorization: 'Bearer outro' } },
        'token without a scheme': { headers: { authorization: TOKEN } },
        'Worker without a secret': { env: {} },
        'empty secret': { env: { PDF_SERVICE_TOKEN: '' }, headers: { authorization: 'Bearer ' } },
    };
    for (const [name, change] of Object.entries(refused)) {
        const response = await send('<p>Teste</p>', change);
        assert.equal(response.status, 401, name);
        assert.deepEqual(await response.json(), { error: 'unauthorized' }, name);
    }
});

await test('bad requests are refused before drawing', async () => {
    const cases = [
        [404, { url: 'https://pdf.test/' }],
        [422, { body: 'not json' }],
        [422, { body: 'null' }],
        [422, { page: { html: 1 } }],
        [422, { page: { margin: { ...MARGIN, left: '30' } } }],
        [422, { page: { margin: { ...MARGIN, left: 500 } } }],
    ];
    for (const [status, change] of cases) {
        assert.equal((await send('<p>Teste</p>', change)).status, status, JSON.stringify(change).slice(0, 80));
    }
});

await test('the size of the body counts, not what its headers say', async () => {
    const large = 'é'.repeat(512 * 1024 + 1);
    for (const length of ['10', '-1', '', String(Buffer.byteLength(large))]) {
        assert.equal((await send('', { body: large, headers: { 'content-length': length } })).status, 413, length);
    }
    assert.equal((await send('', { body: large, without: ['content-length'] })).status, 413);
    assert.equal((await send('<p>Teste</p>', { without: ['content-length'] })).status, 200);
});

await test('files are marked PDF/A-2b, name no person, and are not cached', async () => {
    const response = await send('<p>Teste</p>');
    assert.equal(response.headers.get('content-type'), 'application/pdf');
    assert.equal(response.headers.get('cache-control'), 'no-store');
    const file = Buffer.from(await response.arrayBuffer()).toString('latin1');
    assert.ok(file.startsWith('%PDF-'));
    assert.match(file, /<pdfaid:part>2<\/pdfaid:part>/);
    assert.match(file, /<pdfaid:conformance>B<\/pdfaid:conformance>/);
    assert.match(file, /\/Creator \(ActaZ\)/);
    assert.doesNotMatch(file, /\/Author/);
});

await test('blank lines take their space, and long texts go on to new pages', async () => {
    assert.equal(pageCount(await draw('<p>Início</p><p>Fim</p>')), 1);
    assert.equal(pageCount(await draw(`<p>Início</p>${'<p><br></p>'.repeat(61)}<p>Fim</p>`)), 3);
    assert.ok(pageCount(await draw(`<p>${'palavra '.repeat(60)}</p>`.repeat(60))) > 5);
});

await test('a document cannot make the Worker open an address', async (t) => {
    const fetched = t.mock.method(globalThis, 'fetch', () => Promise.reject(new Error('no network')));
    await draw(
        '<style>@import url(https://example.com/a.css);@font-face{font-family:x;src:url(https://example.com/a.woff2)}</style>' +
            '<link rel="stylesheet" href="https://example.com/b.css"><img src="https://example.com/a.png"><p style="font-family:x">Teste</p>',
    );
    assert.equal(fetched.mock.callCount(), 0);
});

/** The app replaces every other character (`DRAWABLE` in src/services/pdf/html.rs), so this list has to stay true. */
await test('the font has every character the app sends', async () => {
    const source = readFileSync(join(import.meta.dirname, '../src/services/pdf/html.rs'), 'utf8');
    const list = source.slice(source.indexOf('const DRAWABLE'), source.indexOf('];', source.indexOf('const DRAWABLE')));
    const ranges = [...list.matchAll(/'\\u\{([0-9A-F]+)\}'\.\.='\\u\{([0-9A-F]+)\}'/g)].map((range) =>
        range.slice(1).map((code) => Number.parseInt(code, 16)),
    );
    assert.ok(ranges.length > 10);
    const characters = [[0x21, 0x7e], [0xa1, 0xac], [0xae, 0xff], ...ranges].flatMap(([from, to]) =>
        Array.from({ length: to - from + 1 }, (_, at) => String.fromCodePoint(from + at)),
    );
    const missing = [];
    for (let at = 0; at < characters.length; at += 40) {
        const part = characters.slice(at, at + 40);
        const text = part.map((character) => `&#${character.codePointAt(0)};`).join(' ');
        if (glyphs(await draw(`<p>${text}</p>`)).includes('0000')) {
            missing.push(part.join(''));
        }
    }
    assert.deepEqual(missing, []);
    assert.ok(glyphs(await draw('<p>✓</p>')).includes('0000'), 'the check sees a missing character');
});
