// The words about a file over the limit the server takes (#519).
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { refusedWords, sizeProblem, sizeWords, tooLargeWords } from '../resources/js/lib/upload-limit.ts';

const MEGABYTE = 1024 * 1024;

await test('a file over the limit never reads the same as the limit', () => {
    assert.equal(tooLargeWords(11 * MEGABYTE, 10 * MEGABYTE), 'O arquivo tem 11 MB. O máximo é 10 MB.');
    assert.equal(tooLargeWords(10 * MEGABYTE + 1, 10 * MEGABYTE), 'O arquivo tem 10,1 MB. O máximo é 10 MB.');
    assert.equal(sizeWords(1536 * 1024), '1,5 MB');
    assert.equal(sizeWords(512 * 1024), '512 KB');
});

await test('only a chosen file over a known limit is a problem', () => {
    assert.equal(sizeProblem({ size: 10 * MEGABYTE }, 10 * MEGABYTE), null);
    assert.equal(sizeProblem(null, 10 * MEGABYTE), null);
    assert.equal(sizeProblem({ size: 30 * MEGABYTE }, undefined), null);
    assert.match(sizeProblem({ size: 30 * MEGABYTE }, 10 * MEGABYTE), /30 MB/);
});

await test('a refusal from the server is said in words too', () => {
    assert.equal(refusedWords(10 * MEGABYTE), 'O arquivo é grande demais para ser enviado. O máximo é 10 MB.');
    assert.equal(refusedWords(undefined), 'O arquivo é grande demais para ser enviado.');
});
