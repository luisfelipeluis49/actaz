// Fluxo de caixa (#395): the balance the chart starts from, the periods told by keyboard, the table that
// says the same, and a period that is only asked for once it is one.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { act, installDom, key, mount } from './support/dom.mjs';
import { ALIAS, control, fill, freezeClock, isThere, press, signIn, takeCalls } from './support/finance.mjs';

freezeClock('2026-12-22T15:00:00Z');
installDom();
const React = await import('react');
const { default: CashFlow } = await bundle('resources/js/pages/Erp/Finance/CashFlow.tsx', 'finance-cash-flow', ALIAS);

const row = (period, bucket, cents, balance) => ({
    period,
    bucket,
    realized_in_cents: '0',
    realized_out_cents: '0',
    projected_in_cents: '0',
    projected_out_cents: '0',
    personal_expense_cents: '0',
    ...cents,
    running_balance_cents: balance,
});

/* The accounts hold R$ 1.000,00. The server adds late titles first: + 300,00 − 100,00. */
const ROWS = [
    row('Vencidos', 'Vencidos', { projected_in_cents: '30000', projected_out_cents: '10000' }, '120000'),
    row('2026-12-14', 'Realizado', { realized_in_cents: '50000', realized_out_cents: '20000' }, '120000'),
    row('2026-12-21', 'Projetado', { projected_out_cents: '40000' }, '80000'),
    row('2026-12-21', 'Realizado', { realized_out_cents: '6400' }, '80000'),
    row('2027-01-04', 'Projetado', { projected_in_cents: '90000' }, '170000'),
];
const FILTERS = { from: '2026-12-14', until: '2027-01-10', grouping: 'week', account_id: null };
const ADDRESS = '/erp/financeiro/fluxo-de-caixa';

async function open(props = {}) {
    installDom();
    signIn(ADDRESS, ['finance.view']);
    const page = {
        firm: { name: 'Souza Advogados' },
        rows: ROWS,
        accounts: [{ id: 1, name: 'Conta corrente', active: true }],
        filters: FILTERS,
        ...props,
    };
    const view = await mount(React.createElement(CashFlow, page));
    takeCalls();
    return view.unmount;
}

const text = (element) => element?.textContent.replaceAll('\u00a0', ' ').trim() ?? '';
const slider = () => document.querySelector('[role="slider"]');
const spoken = () => slider().getAttribute('aria-valuetext').replaceAll('\u00a0', ' ');
/** What the filters say about the dates. */
const said = () => text(document.querySelector('main [role="search"] [role="status"]'));
/** A cell without what only a phone shows: there the movements stand under the period. */
const wide = (element) => {
    const copy = element.cloneNode(true);
    copy.querySelectorAll('.sm\\:hidden').forEach((phoneOnly) => phoneOnly.remove());
    return copy;
};
const cells = (line) => [...line.children].filter((cell) => !cell.classList.contains('sm:hidden'));
const lines = () =>
    [...document.querySelectorAll('main tbody tr')].map((line) => cells(line).map((cell) => text(wide(cell))));
/** What a phone shows under each period. */
const onPhone = () =>
    [...document.querySelectorAll('main tbody th > span.sm\\:hidden')].map((movements) =>
        [...movements.children].map(text),
    );

await test('cash flow: the sentence at the top starts from what the accounts hold today, before the late titles', async () => {
    const unmount = await open();
    assert.ok(
        text(document.querySelector('main header')).includes(
            'R$ 1.000,00 em caixa hoje, R$ 1.700,00 previstos para 10/01/2027',
        ),
    );
    const late = text(document.querySelector('main section'));
    assert.ok(late.includes('O saldo previsto já conta os vencidos: R$ 300,00 a receber e R$ 100,00 a pagar.'));
    const links = [...document.querySelectorAll('main section a')].map((link) => link.getAttribute('href'));
    assert.deepEqual(links, [
        '/erp/financeiro/titulos?kind=receber&overdue=true',
        '/erp/financeiro/titulos?kind=pagar&overdue=true',
    ]);
    await unmount();
});

await test('cash flow: every period of the calendar is on the chart, and the keyboard tells each one', async () => {
    const unmount = await open();
    assert.equal(slider().getAttribute('aria-valuemax'), '4', 'the week in which nothing moves counts too');
    assert.equal(spoken(), '21 a 27/12/2026: Saídas R$ 64,00, Saídas previstas R$ 400,00, Saldo no fim R$ 800,00');
    await act(() => slider().focus());
    await act(() => key(slider(), 'ArrowRight'));
    assert.equal(spoken(), '28/12/2026 a 03/01/2027: Saldo no fim R$ 800,00');
    await act(() => key(slider(), 'End'));
    assert.equal(spoken(), '04 a 10/01/2027: Entradas previstas R$ 900,00, Saldo no fim R$ 1.700,00');
    await act(() => key(slider(), 'Home'));
    assert.equal(spoken(), '14 a 20/12/2026: Entradas R$ 500,00, Saídas R$ 200,00', 'its balance is not known');
    await act(() => key(slider(), 'ArrowLeft'));
    assert.equal(slider().getAttribute('aria-valuenow'), '1');
    await unmount();
});

await test('cash flow: the table says the same: what happened, the cash of today, and what is expected', async () => {
    const unmount = await open();
    assert.deepEqual(lines(), [
        ['Realizado'],
        ['14 a 20/12/2026', 'R$ 500,00', 'R$ 200,00', ''],
        ['21 a 27/12/2026', '–nada', 'R$ 64,00', ''],
        ['Em caixa hoje, 22/12/2026', 'R$ 1.000,00'],
        ['Previsto'],
        ['Vencidoscontados como se fossem pagos hoje', 'R$ 300,00', 'R$ 100,00', 'R$ 1.200,00'],
        ['21 a 27/12/2026', '–nada', 'R$ 400,00', 'R$ 800,00'],
        ['04 a 10/01/2027', 'R$ 900,00', '–nada', 'R$ 1.700,00'],
    ]);
    assert.deepEqual(onPhone()[0], ['Entradas R$ 500,00', 'Saídas R$ 200,00']);
    assert.deepEqual(onPhone()[1], ['Saídas R$ 64,00']);
    await unmount();
});

await test('cash flow: a period that starts after today starts from a forecast, and says so', async () => {
    const rows = [row('2027-01-04', 'Projetado', { projected_in_cents: '90000' }, '170000')];
    const unmount = await open({ rows, filters: { ...FILTERS, from: '2027-01-04' } });
    const page = text(document.querySelector('main'));
    assert.ok(page.includes('R$ 800,00 previstos em caixa no início de 04/01/2027, R$ 1.700,00 previstos'), page);
    assert.ok(page.includes('O saldo no início de 04/01/2027 é uma previsão'), page);
    assert.deepEqual(lines()[0], ['Previsto no início de 04/01/2027', 'R$ 800,00']);
    assert.doesNotMatch(page, /em caixa hoje, 22/i);
    await unmount();
    const now = await open();
    assert.doesNotMatch(text(document.querySelector('main')), /é uma previsão/);
    await now();
});

await test('cash flow: a later period in which nothing moves still says what is expected by then', async () => {
    const filters = { ...FILTERS, from: '2027-01-04' };
    const unmount = await open({ rows: [], filters, starting_balance_cents: '70000' });
    const page = text(document.querySelector('main'));
    assert.ok(page.includes('R$ 700,00 previstos em caixa no início de 04/01/2027'), page);
    assert.ok(page.includes('O saldo no início de 04/01/2027 é uma previsão'), page);
    assert.ok(page.includes('Nada entra nem sai com estes filtros'), page);
    await unmount();
});

await test('cash flow: another size of period keeps the dates and the account', async () => {
    const unmount = await open({ filters: { ...FILTERS, account_id: 1 } });
    assert.ok(text(document.querySelector('main header')).includes('R$ 1.000,00 em Conta corrente hoje'));
    await press('Mês');
    assert.equal(control('Mês').getAttribute('aria-pressed'), 'true');
    const { from, until } = FILTERS;
    assert.deepEqual(takeCalls(), [['get', ADDRESS, { from, until, account_id: '1', grouping: 'month' }]]);
    await unmount();
});

await test('cash flow: dates ask the server only when they make a period', async () => {
    const unmount = await open();
    const [from, until] = ['from', 'until'].map((name) => document.querySelector(`input[name="${name}"]`));
    await fill(until, '0002-03-01');
    assert.equal(said(), '', 'a year half typed is not a mistake yet');
    await fill(until, '2026-12-01');
    assert.equal(said(), 'A data final deve vir depois da inicial.');
    assert.deepEqual(takeCalls(), []);
    await fill(from, '2026-11-01');
    const asked = { from: '2026-11-01', until: '2026-12-01', grouping: 'week' };
    assert.deepEqual(takeCalls(), [['get', ADDRESS, asked]], 'both dates go, once');
    await fill(until, '2029-01-01');
    assert.equal(said(), 'Use até 12 meses antes e depois de hoje.');
    await press('Limpar filtros');
    assert.deepEqual(takeCalls(), [['get', ADDRESS, { grouping: 'week' }]]);
    assert.deepEqual([from.value, until.value], ['2026-11-22', '2027-03-22']);
    await unmount();
});

await test('cash flow: money that will run out is announced with its date', async () => {
    const rows = [
        row('2026-12-21', 'Projetado', { projected_out_cents: '150000' }, '-50000'),
        row('2027-01-04', 'Projetado', { projected_out_cents: '10000' }, '-60000'),
    ];
    const unmount = await open({ rows });
    const notice = text(document.querySelector('main .bg-danger-subtle'));
    assert.ok(notice.startsWith('O dinheiro previsto acaba em 21 a 27/12/2026'), notice);
    assert.match(notice, /O saldo chega a − R\$ 600,00 em 04 a 10\/01\/2027/);
    await unmount();
});

await test('cash flow: a period in which nothing moves says so', async () => {
    const unmount = await open({ rows: [] });
    assert.equal(slider() === null, true);
    assert.ok(text(document.querySelector('main')).includes('Nada entra nem sai com estes filtros'));
    assert.equal(isThere(control('Exportar CSV')), false);
    await unmount();
});
