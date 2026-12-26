// Every fee in force of a case on "Faturamento por processo" (#519).
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';

const { feesText } = await bundle(
    'resources/js/components/finance/part-b/billing/figures.ts',
    'case-billing-fees-figures',
);

const fee = (kind, amount, more) => ({
    kind,
    amount_cents: amount,
    success_bps: null,
    minimum_cents: null,
    ...more,
});
const plain = (value) => JSON.parse(JSON.stringify(value).replaceAll('\u00a0', ' '));
const SUCCESS = fee('exito', null, { success_bps: 2000, minimum_cents: '500000' });

await test('one fee reads as before', () => {
    assert.deepEqual(plain(feesText([SUCCESS])), {
        main: '20% do êxito',
        notes: ['mínimo de R$ 5.000,00'],
        spoken: '20% do êxito',
    });
    assert.deepEqual(plain(feesText([fee('hora', null)])), { main: 'Por hora', notes: [], spoken: 'Por hora' });
});

await test('several fees are counted and each one is told', () => {
    const { main, notes, spoken } = plain(feesText([fee('contratual_mensal', '150000'), SUCCESS]));
    assert.equal(main, '2 honorários em vigor');
    assert.deepEqual(notes, ['R$ 1.500,00 por mês', '20% do êxito, mínimo de R$ 5.000,00']);
    assert.equal(spoken, '2 honorários em vigor (R$ 1.500,00 por mês; 20% do êxito, mínimo de R$ 5.000,00)');
});
