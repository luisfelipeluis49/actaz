// The reset link keeps its secret behind the `#` (#519, ADR 0062).
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { readResetLink } from '../resources/js/lib/reset-link.js';

const encode = (text) => Buffer.from(text, 'utf8').toString('base64url');

await test('reads the token and the address', () => {
    for (const email of ['ana@escritorio.test', 'joão+á@escritorio.test', 'a?>~@x.test']) {
        assert.deepEqual(readResetLink(`#tok_en-1.${encode(email)}`), { token: 'tok_en-1', email });
    }
});

await test('refuses anything else', () => {
    for (const hash of ['', '#', '#token', '#token.', `#.${encode('a@b.c')}`, '#a.b.c', '#token.%%%', '#token._w']) {
        assert.equal(readResetLink(hash), null, hash);
    }
});
