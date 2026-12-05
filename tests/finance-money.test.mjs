import assert from 'node:assert/strict';
import { test } from 'node:test';
import { formatFinanceCents } from '../resources/js/i18n/finance-money.js';

/** Rule 20: values above 2^53 cents render exactly with integer-safe formatting. */
await test('formats cents above JavaScript safe integer range exactly', () => {
    assert.equal(formatFinanceCents('9007199254740993'), 'R$\u00a090.071.992.547.409,93');
});
