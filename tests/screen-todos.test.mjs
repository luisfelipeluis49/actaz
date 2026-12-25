// A note for developers never reaches a screen (#519: "(TODO(M7))" did). Comments may say what is left to do; any
// other line of the server's or the pages' code may not.
import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';
import { join, relative } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';

const ROOT = fileURLToPath(new URL('..', import.meta.url));
const FOLDERS = ['src', 'crates', 'resources/js', 'resources/views'];
// Takes the legal-review pointer of a stored citation out of what people read.
const ALLOWED = new Set(['src/support/legal_notes.rs']);
const COMMENT_LINE = /^\s*(\/\/|\/\*|\*|\{\/\*|\{#|<!--)/;

function sources(folder) {
    return readdirSync(join(ROOT, folder), { recursive: true, withFileTypes: true })
        .filter((entry) => entry.isFile() && /\.(rs|tsx?|jsx?|html)$/.test(entry.name))
        .map((entry) => relative(ROOT, join(entry.parentPath, entry.name)));
}

const notes = (file) =>
    readFileSync(join(ROOT, file), 'utf8')
        .split('\n')
        .map((line, index) => ({ line: line.split(' // ')[0], at: `${file}:${index + 1}` }))
        .filter(({ line }) => /\b(TODO|FIXME)\b/.test(line) && !COMMENT_LINE.test(line))
        .map(({ at }) => at);

await test('no TODO or FIXME outside a comment', () => {
    const files = FOLDERS.flatMap(sources).filter((file) => !ALLOWED.has(file));
    assert.ok(files.length > 500, 'the folders were read');
    assert.deepEqual(files.flatMap(notes), []);
});
