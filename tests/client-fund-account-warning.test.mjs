import assert from 'node:assert/strict';
import { test } from 'node:test';
import { requiresClientFundAccountConfirmation } from '../resources/js/lib/client-fund-account-warning.js';

await test('bank and cash client-fund accounts require the visible warning and confirmation', () => {
    assert.equal(requiresClientFundAccountConfirmation('banco'), true);
    assert.equal(requiresClientFundAccountConfirmation('caixa'), true);
    assert.equal(requiresClientFundAccountConfirmation('transitoria_terceiros'), false);
});
