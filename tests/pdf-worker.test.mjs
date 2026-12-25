import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';

import { pdf } from '@pdfs/blood-pdf';

import { fonts, handle } from '../deploy/cloudflare-pdf/src/handler.ts';

const TOKEN = 'segredo-de-teste';
const FOOTER = '<div style="font-size:9px">Página <span class="pageNumber"></span></div>';
const MARGIN = { top: 30, right: 20, bottom: 20, left: 30 };
const font = (name) => readFileSync(join(import.meta.dirname, `../node_modules/@pdfs/blood-pdf-fonts/${name}.bin`));
const FACES = { regular: font('serif'), bold: font('serif-bold') };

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
    return handle(request, change.env ?? { PDF_SERVICE_TOKEN: TOKEN }, FACES);
}

async function draw(content) {
    const response = await send(
        `<!doctype html><html lang="pt-BR"><body style="font-family:serif">${content}</body></html>`,
    );
    assert.equal(response.status, 200);
    return Buffer.from(await response.arrayBuffer());
}

const pageCount = (file) => file.toString('latin1').match(/\/Type\s*\/Page\b(?!s)/g).length;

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

await test('files are tagged PDF/A-2b, name no person, and are not cached', async () => {
    const response = await send('<h1>Título</h1><p>Teste</p>');
    assert.equal(response.headers.get('content-type'), 'application/pdf');
    assert.equal(response.headers.get('cache-control'), 'no-store');
    const file = Buffer.from(await response.arrayBuffer()).toString('latin1');
    assert.ok(file.startsWith('%PDF-'));
    assert.match(file, /pdfaid:part="2"/);
    assert.match(file, /pdfaid:conformance="B"/);
    assert.match(file, /\/Creator\s*\(ActaZ\)/);
    assert.doesNotMatch(file, /\/Author/);
    // Screen readers: the structure tree has the heading and the paragraph, in the language of the page.
    assert.match(file, /\/StructTreeRoot/);
    assert.match(file, /\/S\s*\/H1\b/);
    assert.match(file, /\/S\s*\/P\b/);
});

/** The test footer names no font, as a page could: without the serif in every family the render would stop. */
await test('every font is embedded, whatever family a page or footer names', async () => {
    const file = await draw('<p style="font-family:Arial">a</p><p style="font-family:monospace"><b>b</b></p>');
    const names = [...file.toString('latin1').matchAll(/\/BaseFont\s*\/([^\s/>]+)/g)].map((match) => match[1]);
    assert.ok(names.length > 0);
    assert.deepEqual(
        names.filter((name) => !name.includes('+BloodPDFSerif-')),
        [],
    );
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

/** The characters a font file has, from its `cmap` table (formats 4 and 12). */
function characterSet(file) {
    const tables = Array.from({ length: file.readUInt16BE(4) }, (_, at) => 12 + at * 16);
    const cmap = file.readUInt32BE(tables.find((at) => file.toString('latin1', at, at + 4) === 'cmap') + 8);
    const set = new Set();
    for (let at = 0; at < file.readUInt16BE(cmap + 2); at += 1) {
        const table = cmap + file.readUInt32BE(cmap + 8 + at * 8);
        const format = file.readUInt16BE(table);
        for (const code of format === 4 ? segments(file, table) : format === 12 ? groups(file, table) : []) {
            set.add(code);
        }
    }
    return set;
}

function* segments(file, table) {
    const count = file.readUInt16BE(table + 6) / 2;
    for (let at = 0; at < count; at += 1) {
        const end = file.readUInt16BE(table + 14 + at * 2);
        const start = file.readUInt16BE(table + 16 + (count + at) * 2);
        const delta = file.readUInt16BE(table + 16 + (count * 2 + at) * 2);
        const offsetAt = table + 16 + (count * 3 + at) * 2;
        const offset = file.readUInt16BE(offsetAt);
        for (let code = start; code <= end && code !== 0xffff; code += 1) {
            const glyph = offset ? file.readUInt16BE(offsetAt + offset + (code - start) * 2) : code;
            if (glyph && (glyph + delta) & 0xffff) {
                yield code;
            }
        }
    }
}

function* groups(file, table) {
    for (let at = 0; at < file.readUInt32BE(table + 12); at += 1) {
        const last = file.readUInt32BE(table + 20 + at * 12);
        for (let code = file.readUInt32BE(table + 16 + at * 12); code <= last; code += 1) {
            yield code;
        }
    }
}

/** `DRAWABLE` in src/services/pdf/html.rs: what the app keeps above Latin-1. */
function drawable() {
    const source = readFileSync(join(import.meta.dirname, '../src/services/pdf/html.rs'), 'utf8');
    const list = source.slice(source.indexOf('const DRAWABLE'), source.indexOf('];', source.indexOf('const DRAWABLE')));
    const ranges = [...list.matchAll(/'\\u\{([0-9A-F]+)\}'\.\.='\\u\{([0-9A-F]+)\}'/g)];
    return ranges.flatMap((range) => {
        const [from, to] = range.slice(1).map((code) => Number.parseInt(code, 16));
        return Array.from({ length: to - from + 1 }, (_, at) => from + at);
    });
}

const LATIN_1 = Array.from({ length: 0x100 }, (_, code) => code).filter(
    (code) => (code > 0x20 && code < 0x7f) || (code > 0xa0 && code !== 0xad),
);

await test('the app keeps exactly the characters the fonts have', () => {
    const [regular, bold] = [FACES.regular, FACES.bold].map(characterSet);
    const inBoth = [...regular].filter((code) => bold.has(code));
    assert.deepEqual(
        drawable(),
        inBoth.filter((code) => code > 0xff).sort((a, b) => a - b),
    );
    assert.deepEqual(
        LATIN_1.filter((code) => !inBoth.includes(code)),
        [],
    );
});

async function warnings(html) {
    const found = [];
    await pdf(html, {
        metadata: { pdfa: '2b' },
        fonts: fonts(FACES),
        tagged: true,
        onWarning: (warning) => found.push(warning.code),
    });
    return found;
}

await test('the engine draws every character the app keeps, regular and bold', async () => {
    const text = [...LATIN_1, ...drawable()].map((code) => `&#${code};`).join(' ');
    assert.deepEqual(await warnings(`<p>${text}</p><p><b>${text}</b></p>`), []);
    assert.deepEqual(await warnings('<p>漢</p>'), ['missing_glyph'], 'the check sees a missing character');
});

await test('a character no font has does not stop a file, but a dingbat does', async () => {
    assert.equal((await send('<p>漢 😀</p>')).status, 200);
    // blood-pdf would set it in the standard font ZapfDingbats, which PDF/A does not allow: the app never sends one.
    const response = await send('<p>segredo ✓</p>');
    assert.equal(response.status, 500);
    assert.deepEqual(await response.json(), { error: 'render_failed' });
});
