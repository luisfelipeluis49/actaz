// Inadimplência (#395): the ranges in tiles, the clients from the oldest debt on, and what a person
// without access to a case still sees of its title.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { installDom, mount } from './support/dom.mjs';
import { ALIAS, control, isThere, press, signIn } from './support/finance.mjs';

installDom();
const React = await import('react');
const { default: Aging } = await bundle('resources/js/pages/Erp/Finance/Aging.tsx', 'finance-aging', ALIAS);

const late = (id, contact, client, days, bucket, cents, more = {}) => ({
    title_id: id,
    contact_id: contact,
    client_name: client,
    due_on: '2026-11-30',
    overdue_days: days,
    bucket,
    outstanding_cents: cents,
    description: `Honorários ${id}`,
    case_reference: null,
    ...more,
});
/** What the server sends of a case the person may not open. */
const restricted = (days, bucket, cents) => {
    const sentence = 'Processo restrito';
    const row = late(undefined, undefined, sentence, days, bucket, cents);
    return { ...row, description: sentence, case_reference: sentence };
};
const ROWS = [
    late(1, 5, 'Ferrobom', 22, '1–30', '420000'),
    late(2, 5, 'Ferrobom', 53, '31–60', '420000', { case_reference: '0003177-11.2024.8.26.9999' }),
    late(3, 9, 'Otávio Valadares', 129, '>90', '500000'),
    restricted(40, '31–60', '300000'),
    restricted(41, '31–60', '100000'),
];
const TOTALS = { '1–30': '420000', '31–60': '820000', '>90': '500000' };

async function open(rows = ROWS, totals = TOTALS) {
    installDom();
    signIn('/erp/financeiro/inadimplencia', ['finance.view']);
    const page = { firm: { name: 'Souza Advogados' }, rows, totals, today: '2026-12-22' };
    const { container } = await mount(React.createElement(Aging, page));
    return container;
}

const plain = (element) => element.textContent.replaceAll('\u00a0', ' ').replace(/\s+/g, ' ').trim();
const lines = (container) =>
    [...container.querySelectorAll('tbody tr')].map((row) => [...row.children].slice(0, 3).map(plain));

await test('aging: the tiles have the four ranges, also those with nothing', async () => {
    const container = await open();
    assert.ok(plain(container).includes('R$ 17.400,00 em 5 títulos vencidos, o mais antigo há 129 dias'));
    const tiles = [...container.querySelectorAll('[aria-label="Totais por tempo de atraso"] > .grid > *')].map(plain);
    assert.deepEqual(tiles, [
        '1 a 30 diasR$ 4.200,001 título',
        '31 a 60 diasR$ 8.200,003 títulos',
        '61 a 90 diasR$ 0,00Nada em atraso',
        'Mais de 90 diasR$ 5.000,001 título',
    ]);
});

await test('aging: one row for each client, the oldest debt first, and it opens on the titles', async () => {
    const container = await open();
    const rows = [
        ['OVOtávio ValadaresHonorários 3', '129 diasdesde 30/11/2026', 'R$ 5.000,00'],
        ['FFerrobom2 títulos', '53 diasdesde 30/11/2026', 'R$ 8.400,00'],
        ['Processo restrito2 títulos', '41 diasdesde 30/11/2026', 'R$ 4.000,00'],
    ];
    assert.deepEqual(lines(container), rows);
    assert.equal(
        control('Ver títulos vencidos de Ferrobom').getAttribute('href'),
        '/erp/financeiro/titulos?kind=receber&overdue=true&contact_id=5',
    );
    await press('2 títulos de Ferrobom');
    assert.deepEqual(lines(container).slice(2, 4), [
        ['Honorários 20003177-11.2024.8.26.9999', '53 diasdesde 30/11/2026', 'R$ 4.200,00'],
        ['Honorários 1', '22 diasdesde 30/11/2026', 'R$ 4.200,00'],
    ]);
    await press('2 títulos de Processo restrito');
    assert.equal(lines(container).length, 5, 'one client is open at a time');
    assert.equal(lines(container)[3][0], 'Só a equipe do processo vê estes dados');
    assert.equal(isThere(control('Ver títulos vencidos de Processo restrito')), false);
});

await test('aging: the largest debts come first when the amount is asked for', async () => {
    const container = await open();
    const names = () => lines(container).map(([name]) => name.slice(0, 4));
    await press('Em aberto');
    assert.deepEqual(names(), ['FFer', 'OVOt', 'Proc']);
    await press('Em aberto');
    assert.deepEqual(names(), ['Proc', 'OVOt', 'FFer']);
    await press('Atraso');
    assert.deepEqual(names(), ['OVOt', 'FFer', 'Proc']);
});

await test('aging: with nothing late there is only good news', async () => {
    const container = await open([], {});
    assert.ok(plain(container).includes('Nenhum cliente em atraso'));
    assert.equal(isThere(container.querySelector('table')), false);
});
