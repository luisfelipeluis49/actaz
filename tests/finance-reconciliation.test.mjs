// Conciliação bancária (#395): lines matched with one press, the ones that need a dialog, what was done
// and can be undone, and the statement that comes in.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { act, installDom, mount } from './support/dom.mjs';
import {
    ALIAS,
    control,
    dialog,
    dismissToasts,
    field,
    fill,
    freezeClock,
    isThere,
    press,
    signIn,
    submit,
    takeCalls,
} from './support/finance.mjs';

freezeClock('2026-12-22T15:00:00Z');
installDom();
const React = await import('react');
const { default: Reconciliation } = await bundle(
    'resources/js/pages/Erp/Finance/Reconciliation.tsx',
    'finance-reconciliation',
    ALIAS,
);

const URL = '/erp/financeiro/conciliacao';
const entry = (id, date, distance, more = {}) => ({
    entry_id: id,
    occurred_on: date,
    amount_cents: '126000',
    direction: 'saida',
    description: `Custas ${id}`,
    date_distance: distance,
    case_reference: null,
    ...more,
});
const line = (id, memo, more = {}) => ({
    id,
    posted_on: '2026-12-18',
    amount_cents: '-126000',
    memo,
    status: 'pendente',
    ignored_reason: null,
    suggestions: [],
    matched_entry_id: null,
    matched_entry_description: null,
    matched_entry_case_reference: null,
    ...more,
});
const GUIDE = line(1, 'GUIA DE CUSTAS', {
    suggestions: [
        entry(11, '2026-12-17', 1, { case_reference: '0006611-14.2025.3.00.9999' }),
        entry(12, '2026-12-21', 3),
    ],
});
const FEE = line(2, 'TARIFA', { amount_cents: '-3990' });
const CATEGORIES = [
    { id: 5, code: 'honorarios', name: 'Honorários', nature: 'receita', active: true },
    { id: 7, code: 'tarifas', name: 'Tarifas bancárias', nature: 'despesa', active: true },
    { id: 8, code: 'valores_terceiros', name: 'Valores de terceiros', nature: 'passivo_terceiros', active: true },
];
const SUMMARY = {
    ledger_balance_cents: '8900000',
    statement_ledger_balance_cents: '8829337',
    statement_balance_cents: '8325347',
    statement_balance_date: '2026-12-22',
    difference_cents: '-503990',
    pending_count: 2,
    reconciled_count: 7,
    ignored_count: 1,
    unmatched_entry_count: 3,
};
const ONE_PAGE = { page: 1, last_page: 1 };

const pageWith = (props) => ({
    firm: { name: 'Souza Advogados' },
    accounts: [
        { id: 1, name: 'Conta corrente', kind: 'banco', active: true },
        { id: 2, name: 'Caixa pequeno', kind: 'caixa', active: true },
    ],
    categories: CATEGORIES,
    selected_account_id: 1,
    filters: { from: '2026-12', until: '2026-12' },
    pending_lines: [GUIDE, FEE],
    reconciled_lines: [line(3, 'PIX PERITO', { matched_entry_id: 90, matched_entry_description: 'Perícia contábil' })],
    ignored_lines: [line(4, 'APLICACAO CDB', { ignored_reason: 'Aplicação automática' })],
    pending_pagination: ONE_PAGE,
    reconciled_pagination: ONE_PAGE,
    ignored_pagination: ONE_PAGE,
    summary: SUMMARY,
    can_manage: true,
    ...props,
});

async function open(props = {}) {
    installDom();
    signIn(URL, ['finance.view', 'finance.manage']);
    const element = (next) => React.createElement(Reconciliation, pageWith(next));
    const { container, rerender } = await mount(element(props));
    return { container, again: (next) => rerender(element(next)) };
}

const plain = (element) => element.textContent.replaceAll('\u00a0', ' ');
const main = (container) => plain(container.querySelector('main'));
const tabs = (container) => [...container.querySelectorAll('main [role="tab"]')];
const rows = (container) => [...container.querySelectorAll('[role="tabpanel"]:not([hidden]) tbody tr')].map(plain);
const refuse = (errors) => {
    globalThis.__INERTIA_ERRORS__ = errors;
};

await test('reconciliation: what is left to do comes first, then how the two balances compare', async () => {
    const { container } = await open();
    assert.match(main(container), /2 linhas esperam conciliação em dezembro/);
    assert.match(main(container), /Linhas conciliadas7 de 102 pendentes, 1 ignorada/);
    assert.match(main(container), /Diferença− R\$ 5\.039,90Extrato menos sistema/);
    assert.match(main(container), /3 lançamentos do período fora do extrato/);
    assert.deepEqual(tabs(container).map(plain), ['Pendentes2', 'Conciliadas7', 'Ignoradas1']);
});

await test('reconciliation: one press matches a line, and the focus goes on to the next one', async () => {
    const { container, again } = await open();
    assert.match(rows(container)[0], /GUIA DE CUSTASSaída de − R\$ 1\.260,00Custas 111 dia antes, em 17\/12 · 0006611/);
    await act(() => control('Conciliar GUIA DE CUSTAS', container).focus());
    await press('Conciliar GUIA DE CUSTAS', container);
    assert.deepEqual(takeCalls(), [['post', `${URL}/linhas/1/conciliar`, { entry_id: 11 }], ['reload']]);
    await again({ pending_lines: [FEE], summary: { ...SUMMARY, pending_count: 1, reconciled_count: 8 } });
    assert.match(main(container), /1 linha espera conciliação em dezembro/);
    assert.equal(document.activeElement.getAttribute('aria-label'), 'Lançar TARIFA');
});

await test('reconciliation: another entry of the same amount can be the one', async () => {
    const { container } = await open();
    await press('Ações de GUIA DE CUSTAS', container);
    await press('Ver mais 1 parecido');
    assert.equal(rows(container)[1], 'ouCustas 123 dias depois, em 21/12Conciliar');
    await press('Conciliar GUIA DE CUSTAS com Custas 12', container);
    assert.deepEqual(takeCalls()[0], ['post', `${URL}/linhas/1/conciliar`, { entry_id: 12 }]);
});

await test('reconciliation: a refusal is read, and the line stays', async () => {
    const { container } = await open();
    refuse({ sod: 'Outra pessoa precisa conciliar este lançamento.' });
    await press('Conciliar GUIA DE CUSTAS', container);
    assert.equal(takeCalls().length, 1, 'nothing is read again');
    assert.match(plain(document.body), /A linha não foi conciliadaOutra pessoa precisa conciliar/);
    assert.equal(rows(container).length, 2);
    await dismissToasts();
});

await test('reconciliation: a line the books do not have becomes an entry, with the likely categories first', async () => {
    const { container } = await open();
    await press('Lançar TARIFA', container);
    assert.match(plain(dialog()), /R\$ 39,90 que saíram em 18\/12\/2026: TARIFA/);
    const options = [...field('Categoria', dialog()).options].map(({ text }) => text);
    assert.deepEqual(options.slice(1), ['Tarifas bancárias', 'Honorários'], 'clients’ money has its own screens');
    await fill(field('Categoria', dialog()), '7');
    await submit();
    const saved = { category_id: 7, income_refund: false };
    assert.deepEqual(takeCalls(), [['post', `${URL}/linhas/2/lancamento`, saved], ['reload']]);
    assert.equal(isThere(dialog()), false);
    await dismissToasts();
});

await test('reconciliation: the dialog of a new entry warns when the money is in the books already', async () => {
    const later = entry(13, '2027-02-10', 54);
    const paid = entry(14, '2027-02-10', 0, { paid_on: '2027-01-20', description: 'PIX do cliente' });
    const { container } = await open({ pending_lines: [{ ...GUIDE, suggestions: [later, paid] }, FEE] });
    await press('Ações de GUIA DE CUSTAS', container);
    await press('Criar lançamento');
    const said = plain(dialog());
    assert.match(said, /Já existem lançamentos com este valor\..*Um novo lançamento contaria o valor duas vezes\./);
    assert.match(said, /Custas 13 · 54 dias depois, em 10\/02\/2027/);
    assert.match(said, /PIX do cliente · Pago em 20\/01\/2027, registrado em 10\/02/);
    await press('Cancelar', dialog());
    await press('Lançar TARIFA', container);
    assert.doesNotMatch(plain(dialog()), /Já existe/);
});

await test('reconciliation: money that left on an income category asks whether it is a refund', async () => {
    const { container } = await open();
    await press('Lançar TARIFA', container);
    const refund = () => dialog().querySelector('input[type="checkbox"]');
    assert.equal(isThere(refund()), false);
    await fill(field('Categoria', dialog()), '5');
    await act(() => refund().click());
    await submit();
    const saved = { category_id: 5, income_refund: true };
    assert.deepEqual(takeCalls()[0], ['post', `${URL}/linhas/2/lancamento`, saved]);
    await dismissToasts();
});

await test('reconciliation: a line is left out with a reason, and what was done can be undone', async () => {
    const { container } = await open();
    await press('Ações de TARIFA', container);
    await press('Ignorar linha');
    await fill(field('Motivo', dialog()), 'Tarifa estornada pelo banco');
    await submit();
    const reason = { reason: 'Tarifa estornada pelo banco' };
    assert.deepEqual(takeCalls()[0], ['post', `${URL}/linhas/2/ignorar`, reason]);
    await dismissToasts();
    await act(() => tabs(container)[1].click());
    assert.match(rows(container)[0], /PIX PERITO.*Perícia contábil/);
    await press('Desfazer PIX PERITO', container);
    await act(() => tabs(container)[2].click());
    assert.match(rows(container)[0], /APLICACAO CDB.*Aplicação automática/);
    await press('Reativar APLICACAO CDB', container);
    const addresses = takeCalls().filter(([method]) => method === 'post');
    assert.deepEqual(
        addresses.map(([, address]) => address),
        [`${URL}/linhas/3/desfazer`, `${URL}/linhas/4/reativar`],
    );
});

await test('reconciliation: a statement comes in for the account on screen', async () => {
    const { container } = await open();
    await press('Importar extrato', container);
    assert.equal(field('Conta', dialog()).value, '1');
    const input = dialog().querySelector('input[type="file"]');
    const choose = (name) => {
        Object.defineProperty(input, 'files', { value: [new window.File(['x'], name)], configurable: true });
        return act(() => input.dispatchEvent(new window.Event('change', { bubbles: true })));
    };
    await choose('extrato.pdf');
    assert.match(plain(dialog()), /Este tipo de arquivo não é aceito/);
    await choose('extrato.ofx');
    await submit();
    const [[method, address, data]] = takeCalls();
    assert.deepEqual([method, address], ['post', `${URL}/importacoes`]);
    assert.deepEqual([data.account_id, data.statement.name], [1, 'extrato.ofx']);
    assert.match(plain(document.body), /Extrato importado/);
    await dismissToasts();
});

await test('reconciliation: the months make a period, and clearing goes back to this one', async () => {
    const filters = { from: '2026-10', until: '2026-11' };
    const { container } = await open({ filters });
    assert.match(main(container), /esperam conciliação em outubro a novembro/);
    const [from] = ['from', 'until'].map((name) => container.querySelector(`main select[name="${name}"]`));
    const later = [...from.options].filter((option) => option.disabled).map(({ value }) => value);
    assert.deepEqual(later, ['2026-12'], 'the first month is never after the last');
    await fill(from, '2026-11');
    await press('Limpar filtros', container);
    const asked = takeCalls().map(([, address, data]) => [address, data]);
    assert.deepEqual(asked, [
        [URL, { from: '2026-11', until: '2026-11' }],
        [URL, {}],
    ]);
});

await test('reconciliation: with nothing imported the page asks for the statement; who may only look is asked nothing', async () => {
    const nothing = { pending_count: 0, reconciled_count: 0, ignored_count: 0 };
    const noBalance = { statement_balance_cents: null, statement_balance_date: null, difference_cents: null };
    const summary = { ...SUMMARY, ...nothing, ...noBalance };
    const { container } = await open({ summary, pending_lines: [], reconciled_lines: [], ignored_lines: [] });
    assert.match(main(container), /Nenhum extrato importado em dezembro/);
    assert.match(main(container), /Importe o arquivo do banco/);
    assert.equal(tabs(container).length, 0);
    const { container: viewer } = await open({ can_manage: false });
    assert.equal(isThere(control('Importar extrato', viewer)), false);
    assert.equal(viewer.querySelectorAll('tbody button').length, 0);
    const { container: bare } = await open({ accounts: [], summary: null, selected_account_id: null });
    assert.match(main(bare), /Nenhuma conta cadastrada/);
});
