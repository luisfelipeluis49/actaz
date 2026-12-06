import assert from 'node:assert/strict';
import { test } from 'node:test';

import { formatConversion, formatMonth } from '../resources/js/components/crm/report-format.js';

const EMPTY = 'Sem desfecho';

await test('conversion is shown as a pt-BR percentage with one decimal', () => {
    assert.equal(formatConversion(3333, EMPTY), '33,3%');
    assert.equal(formatConversion(6667, EMPTY), '66,7%');
    assert.equal(formatConversion(9999, EMPTY), '100,0%');
    assert.equal(formatConversion(10000, EMPTY), '100,0%');
    assert.equal(formatConversion(0, EMPTY), '0,0%');
});

await test('a missing outcome shows the empty label', () => {
    assert.equal(formatConversion(null, EMPTY), EMPTY);
});

await test('months are shown as MM/YYYY', () => {
    assert.equal(formatMonth('2027-01'), '01/2027');
    assert.equal(formatMonth('2026-12'), '12/2026');
});
