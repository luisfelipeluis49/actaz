// Visão geral do financeiro (#395): balances, entries and their filters, and the dialogs behind "Mais".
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
    isThere,
    press,
    signIn,
    submit,
    takeCalls,
} from './support/finance.mjs';

installDom();
const React = await import('react');
const { default: Ledger } = await bundle('resources/js/pages/Erp/Finance/Index.tsx', 'finance-ledger', ALIAS);

const account = (id, kind, name, balance, more = {}) => ({
    id,
    kind,
    name,
    bank_code: null,
    branch: '0001',
    account_number_last4: kind === 'banco' ? '2345' : null,
    account_number_present: kind === 'banco',
    active: true,
    opening_balance_cents: '0',
    opened_on: '2026-01-02',
    balance_cents: balance,
    ...more,
});
const category = (id, code, name, nature) => ({ id, code, name, nature, active: true });
const entry = (id, more) => ({
    id,
    account_id: 1,
    account_name: 'Conta corrente',
    category_id: 1,
    category_name: 'Aluguel',
    nature: 'despesa',
    amount_cents: '1180000',
    direction: 'saida',
    occurred_on: '2026-12-07',
    competence_month: '2026-12-01',
    description: `Lançamento ${id}`,
    case_reference: null,
    reverses_entry_id: null,
    reversal_reason: null,
    active_title_settlement_id: null,
    transfer_group_id: null,
    ...more,
});
const ENTRIES = [
    entry(5, { reverses_entry_id: 3, reversal_reason: 'Lançado em dobro', direction: 'entrada' }),
    entry(4, { active_title_settlement_id: 9, direction: 'entrada', category_id: 2, category_name: 'Honorários' }),
    entry(3),
    entry(2, { account_id: 2, account_name: 'Caixa pequeno', occurred_on: '2026-11-30' }),
];

async function open(props = {}, { permissions = ['finance.view', 'finance.manage'], isAdministrator = false } = {}) {
    installDom();
    signIn('/erp/financeiro', permissions, { isAdministrator });
    globalThis.fetch = async () => ({ ok: false, status: 404, headers: new Map() });
    const page = {
        firm: { name: 'Souza Advogados' },
        accounts: [
            account(2, 'caixa', 'Caixa pequeno', '112000'),
            account(1, 'banco', 'Conta corrente', '8828100'),
            account(3, 'transitoria_terceiros', 'Valores de clientes', '500000'),
        ],
        categories: [
            category(1, 'aluguel', 'Aluguel', 'despesa'),
            category(2, 'honorarios', 'Honorários', 'receita'),
            category(3, 'sucumbencia_cota', 'Sucumbência do escritório', 'receita'),
            category(4, 'retirada', 'Despesa do sócio', 'despesa_pessoal'),
        ],
        entries: ENTRIES,
        fiscal: { legal_form: 'sociedade', tax_regime: 'simples_nacional', revenue_recognition: 'caixa' },
        personal_expense_warning: false,
        client_fund_overdue_count: 0,
        ...props,
    };
    const { container } = await mount(React.createElement(Ledger, page));
    return container;
}

const rows = (container) =>
    [...container.querySelectorAll('[role="tabpanel"]:not([hidden]) tbody tr')].map((row) => row.textContent);
const main = (container) => container.querySelector('main').textContent.replaceAll('\u00a0', ' ');

await test('ledger: clients’ money is never added to the balance of the firm', async () => {
    const container = await open();
    assert.match(main(container), /R\$ 89\.401,00 em 2 contas, além de R\$ 5\.000,00 de terceiros/);
    assert.match(main(container), /Conta corrente\s*R\$ 88\.281,00\s*Banco · final 2345/);
});

await test('ledger: late duties to clients come first, with the way to them', async () => {
    const container = await open({ client_fund_overdue_count: 2 });
    assert.match(main(container), /2 recebimentos de terceiros exigem atenção/);
    assert.equal(
        control('Ver valores de terceiros', container).getAttribute('href'),
        '/erp/financeiro/valores-de-terceiros',
    );
});

await test('ledger: entries say which way the money went and what was undone', async () => {
    const container = await open();
    const [reversal, settled, reversed] = rows(container);
    assert.match(reversal, /Estorno.*Motivo: Lançado em dobro.*Entrada de/);
    assert.match(reversed, /Estornado.*Saída de/);
    assert.equal(isThere(control('Ações de Lançamento 5', container)), false, 'a reversal cannot be reversed');
    assert.match(settled, /Honorários/);
    await press('Ações de Lançamento 4', container);
    assert.equal(
        control('Estornar baixa no título').getAttribute('href'),
        '/erp/financeiro/titulos?kind=receber',
        'a payment of a title is undone in the title',
    );
});

await test('ledger: filters hide rows on the spot, and an account leads to its entries', async () => {
    const container = await open();
    await fill(container.querySelector('select[name="month"]'), '2026-11');
    assert.equal(rows(container).length, 1);
    await press('Limpar filtros', container);
    assert.equal(rows(container).length, 4);
    await press('Contas', container);
    await press('Ações de Caixa pequeno', container);
    await press('Ver lançamentos');
    assert.equal(control('Lançamentos', container).getAttribute('aria-selected'), 'true');
    assert.deepEqual(
        rows(container).map((row) => row.includes('Lançamento 2')),
        [true],
    );
    assert.deepEqual(takeCalls(), [], 'the page already has them: nothing is asked of the server');
});

await test('ledger: a new entry starts at the bank and leaves reserved categories out', async () => {
    await open();
    await press('Novo lançamento');
    const form = dialog();
    assert.equal(field('Conta', form).value, '1');
    const names = [...field('Categoria', form).options].map((option) => option.textContent);
    assert.deepEqual(names, ['Selecione', 'Aluguel', 'Honorários', 'Despesa do sócio']);
    await fill(field('Categoria', form), '4');
    assert.match(form.querySelector('[role="alert"]').textContent, /Despesas pessoais não podem ser lançadas/);
    await fill(field('Categoria', form), '1');
    assert.equal(isThere(form.querySelector('[role="alert"]')), false);
    await press('Saída', form);
    await fill(field('Valor (R$)', form), '380,00');
    await fill(field('Descrição', form), 'Cópias');
    await fill(field('Data do movimento', form), '2026-11-28');
    await submit();
    assert.deepEqual(takeCalls(), [
        [
            'post',
            '/erp/financeiro/lancamentos',
            {
                account_id: 1,
                category_id: 1,
                amount_brl: '380,00',
                direction: 'saida',
                occurred_on: '2026-11-28',
                competence_month: '2026-11-01',
                description: 'Cópias',
                contact_id: null,
                legal_case_id: null,
                income_refund: false,
            },
        ],
    ]);
    assert.equal(isThere(dialog()), false);
});

await test('ledger: money out on an income category asks whether it is a refund', async () => {
    await open();
    await press('Novo lançamento');
    const form = dialog();
    const refund = () => form.querySelector('input[type="checkbox"]');
    await fill(field('Categoria', form), '2');
    assert.equal(isThere(refund()), false, 'money that comes in is income');
    await press('Saída', form);
    assert.equal(refund().checked, false, 'never ticked in advance');
    assert.match(form.textContent, /diminui a receita e os impostos estimados/);
    await act(() => refund().click());
    await fill(field('Valor (R$)', form), '380,00');
    await fill(field('Descrição', form), 'Devolução');
    await submit();
    const [, , data] = takeCalls()[0];
    assert.deepEqual([data.category_id, data.direction, data.income_refund], [2, 'saida', true]);
});

await test('ledger: transfer, account and category from "Mais"; the result comes to the front', async () => {
    const container = await open();
    const more = async (item) => {
        await press('Mais', container.querySelector('main'));
        await press(item);
    };
    await more('Transferir entre contas');
    await fill(field('Para', dialog()), '1');
    assert.deepEqual(
        [field('De', dialog()).value, field('Para', dialog()).value],
        ['2', '1'],
        'never the same account on both sides',
    );
    await press('Cancelar', dialog());
    await more('Nova categoria');
    await fill(field('Nome', dialog()), 'Honorários de êxito');
    await submit();
    assert.deepEqual(takeCalls(), [
        [
            'post',
            '/erp/financeiro/categorias',
            { code: 'honorarios_de_exito', name: 'Honorários de êxito', nature: 'receita' },
        ],
    ]);
    assert.equal(control('Categorias', container).getAttribute('aria-selected'), 'true');
    await more('Nova conta');
    await fill(field('Número da conta', dialog()), '12.345-6');
    await fill(field('Tipo', dialog()), 'caixa');
    assert.equal(isThere(field('Agência', dialog())), false, 'cash has no bank behind it');
    await fill(field('Nome da conta', dialog()), 'Caixa');
    await submit();
    const [, , data] = takeCalls()[0];
    assert.deepEqual([data.kind, data.account_number, data.branch], ['caixa', '', '']);
});

await test('ledger: the tax settings are on their own page, at the regime', async () => {
    const container = await open();
    await press('Mais', container.querySelector('main'));
    const menu = document.querySelector('[role="menu"]');
    assert.equal(control('Configurações fiscais', menu).getAttribute('href'), '/erp/adm/impostos/config#regime');
});

await test('ledger: closing an account asks first; only an administrator opens it again', async () => {
    const container = await open();
    await press('Ações de Caixa pequeno', container);
    await press('Desativar');
    assert.deepEqual(takeCalls(), []);
    await press('Desativar conta', dialog());
    assert.deepEqual(takeCalls(), [['patch', '/erp/financeiro/contas/2', {}]]);
    const closed = { accounts: [account(2, 'caixa', 'Caixa pequeno', '0', { active: false })] };
    const manager = await open(closed);
    await press('Ações de Caixa pequeno', manager);
    assert.equal(isThere(control('Reativar')), false);
    const administrator = await open(closed, { isAdministrator: true });
    await press('Ações de Caixa pequeno', administrator);
    await press('Reativar');
    assert.deepEqual(takeCalls(), [['post', '/erp/financeiro/contas/2/reativar', {}]]);
});

await test('ledger: who may only look has no actions, and only administrators get the book', async () => {
    const viewer = await open({}, { permissions: ['finance.view'] });
    assert.equal(isThere(control('Mais', viewer.querySelector('main'))), false);
    assert.equal(isThere(control('Novo lançamento', viewer)), false);
    const administrator = await open({}, { permissions: ['finance.view'], isAdministrator: true });
    await press('Mais', administrator.querySelector('main'));
    await press('Livro-Caixa');
    await fill(field('De', dialog()), '2027-01');
    assert.match(dialog().textContent, /O mês final precisa ser igual ou posterior ao mês inicial/);
    await fill(field('De', dialog()), '2026-01');
    const until = field('Até', dialog()).value;
    await act(() => submit());
    assert.deepEqual(takeCalls(), [['visit', `/erp/financeiro/livro-caixa?from=2026-01&until=${until}`]]);
});
