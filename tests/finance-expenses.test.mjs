// Despesas de processos (#395): the sentence at the top, the row that opens, and the dialogs.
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
const { default: Expenses } = await bundle('resources/js/pages/Erp/Finance/Expenses.tsx', 'finance-expenses', ALIAS);

const receipt = (id) => ({ id, original_name: `guia-${id}.pdf`, sha256: '', size_bytes: 122880, mime_type: '' });
const expense = (id, more = {}) => ({
    id,
    legal_case_id: 8,
    case_reference: '0006611-14.2025.3.00.9999',
    contact_id: 4,
    contact_name: 'Transportes Vale do Ipê',
    incurred_on: '2026-12-17',
    amount_cents: '126000',
    opponent_reimbursed_cents: '0',
    category_id: 11,
    category_name: 'Custas adiantadas',
    description: `Despesa ${id}`,
    supplier: null,
    reimbursable: true,
    funding_state: 'adiantada_escritorio_pendente',
    status: 'registrada',
    paid_on: '2026-12-17',
    receipt_count: 0,
    reimbursement_title_id: null,
    receipts: [],
    ...more,
});
const withReceipt = (id, more) => expense(id, { receipt_count: 1, receipts: [receipt(id)], ...more });
const BY_CLIENT = { funding_state: 'paga_pelo_cliente', reimbursable: false, paid_on: null };
const EXPENSES = [
    withReceipt(1),
    expense(2),
    withReceipt(3, { contact_id: 5, contact_name: 'Ferrobom', opponent_reimbursed_cents: '26000' }),
    expense(4, BY_CLIENT),
    withReceipt(5, { status: 'em_reembolso', reimbursement_title_id: 7 }),
    expense(6, { status: 'cancelada' }),
];

async function open(props = {}, url = '/erp/financeiro/despesas', permissions = ['finance.view', 'finance.manage']) {
    installDom();
    signIn(url, permissions);
    globalThis.fetch = async () => ({ ok: false, status: 404, headers: new Map() });
    const expenses = props.expenses ?? EXPENSES;
    const page = {
        firm: { name: 'Souza Advogados' },
        expenses,
        page: 1,
        per_page: 100,
        total: expenses.length,
        total_cents: '756000',
        accounts: [{ id: 1, name: 'Conta corrente', kind: 'banco', active: true }],
        categories: [
            { id: 7, code: 'aluguel', name: 'Aluguel', nature: 'despesa', active: true },
            { id: 11, code: 'custas_adiantadas', name: 'Custas adiantadas', nature: 'despesa', active: true },
        ],
        case_id: null,
        contact_id: null,
        can_manage: true,
        can_log: true,
        is_case_context: false,
        ...props,
    };
    const { container } = await mount(React.createElement(Expenses, page));
    return container;
}

const main = (container) => container.querySelector('main').textContent.replaceAll('\u00a0', ' ');
const plain = (element) => element.textContent.replaceAll('\u00a0', ' ');
const states = (container) =>
    [...container.querySelectorAll('tbody tr')].map((row) => row.children[4].firstElementChild.textContent);
const checks = () => [...dialog().querySelectorAll('li input')].map((box) => (box.disabled ? 'off' : box.checked));

await test('expenses: the first sentence says what the clients still owe', async () => {
    const container = await open();
    assert.match(main(container), /R\$ 7\.560,00 em 6 despesas, R\$ 3\.520,00 a cobrar dos clientes/);
    const many = await open({ total: 240 });
    assert.doesNotMatch(main(many), /a cobrar dos clientes/, 'one page cannot speak for the others');
});

await test('expenses: each row says where its money stands', async () => {
    const container = await open();
    assert.deepEqual(states(container), [
        'A cobrar',
        'A cobrar',
        'A cobrar',
        'Paga pelo cliente',
        'Em reembolso',
        'Cancelada',
    ]);
    assert.equal(isThere(control('Ações de Despesa 6', container)), true);
    await press('Ações de Despesa 6', container);
    assert.equal(isThere(control('Editar')), false, 'a cancelled expense does not change');
});

await test('expenses: a row opens on its receipts and on how the money comes back', async () => {
    const container = await open();
    await press('1 arquivo de Despesa 3', container);
    const [receipts, refund] = container.querySelectorAll('tbody section');
    assert.equal(control('guia-3.pdf', receipts).getAttribute('href'), '/erp/financeiro/comprovantes/3');
    assert.match(plain(refund), /Pago pela parte contráriaR\$ 260,00Falta receberR\$ 1\.000,00/);
    await press('Registrar pagamento da parte contrária', refund);
    await fill(field('Valor (R$)', refund), '100,00');
    await fill(field('Recebido em', refund), '2026-12-20');
    await act(() => refund.querySelector('form').requestSubmit());
    const [[method, url, data], again] = takeCalls();
    assert.deepEqual([method, url], ['post', '/erp/financeiro/despesas/3/reembolso-parte-contraria']);
    assert.deepEqual(data, { account_id: 1, amount_brl: '100,00', received_on: '2026-12-20' });
    assert.deepEqual(again, ['reload'], 'the address on screen is read again');
    assert.equal(isThere(field('Valor (R$)', refund)), false, 'the form folds back into its button');
    await dismissToasts();
});

await test('expenses: a file is chosen first and sent after; a wrong one is refused on the spot', async () => {
    const container = await open();
    await press('Anexar comprovante de Despesa 2', container);
    const input = container.querySelector('input[type="file"]');
    const choose = (file) =>
        act(() => {
            Object.defineProperty(input, 'files', { value: [file], configurable: true });
            input.dispatchEvent(new window.Event('change', { bubbles: true }));
        });
    await choose(new File(['x'], 'planilha.xlsx', { type: 'application/vnd.ms-excel' }));
    assert.match(main(container), /Este tipo de arquivo não é aceito/);
    const form = input.closest('form');
    assert.equal(isThere(control('Anexar', form)), false);
    await choose(new File(['x'], 'guia.pdf', { type: 'application/pdf' }));
    assert.deepEqual(takeCalls(), [], 'nothing is sent by choosing');
    await act(() => form.requestSubmit());
    const [[method, url, data]] = takeCalls();
    assert.deepEqual([method, url], ['post', '/erp/financeiro/despesas/2/comprovantes']);
    assert.equal(data.receipt.name, 'guia.pdf');
    await dismissToasts();
});

await test('expenses: a new one starts with the usual category and the payment follows the date', async () => {
    await open();
    await press('Registrar despesa');
    const form = dialog();
    assert.equal(field('Categoria', form).value, '11');
    await fill(field('Data da despesa', form), '2026-12-10');
    assert.equal(field('Data do pagamento', form).value, '2026-12-10');
    assert.equal(field('Data do pagamento', form).required, true);
    await fill(field('Processo (ID)', form), '8');
    await fill(field('Descrição', form), 'Custas iniciais');
    await fill(field('Valor (R$)', form), '485,00');
    await fill(field('Sai da conta', form), '1');
    await submit();
    const [[method, url, data], again] = takeCalls();
    assert.deepEqual([method, url, again], ['post', '/erp/financeiro/despesas', ['reload']]);
    assert.deepEqual(data, {
        legal_case_id: 8,
        incurred_on: '2026-12-10',
        amount_brl: '485,00',
        category_id: 11,
        description: 'Custas iniciais',
        supplier: '',
        reimbursable: true,
        funding_state: 'adiantada_escritorio_pendente',
        paid_on: '2026-12-10',
        payment_account_id: 1,
    });
    assert.equal(isThere(dialog()), false);
    await dismissToasts();
});

await test('expenses: what the client paid leaves no account and no debt behind', async () => {
    const url = '/erp/financeiro/despesas?status=registrada';
    await open({}, url);
    await press('Registrar despesa');
    const form = dialog();
    await fill(field('Processo (ID)', form), '8');
    await fill(field('Descrição', form), 'Parecer');
    await fill(field('Valor (R$)', form), '100');
    await fill(field('Sai da conta', form), '1');
    await fill(field('Quem pagou', form), 'paga_pelo_cliente');
    assert.equal(isThere(field('Sai da conta', form)), false);
    await submit();
    const [[, , data], cleared] = takeCalls();
    assert.deepEqual([data.reimbursable, data.payment_account_id], [false, null]);
    assert.deepEqual(cleared.slice(0, 3), ['get', '/erp/financeiro/despesas', {}], 'filters let go of the new row');
    await dismissToasts();
});

await test('expenses: an edit starts filled in, and a refusal without a field is still read', async () => {
    const container = await open();
    await press('Ações de Despesa 1', container);
    await press('Editar');
    const form = dialog();
    assert.equal(field('Valor (R$)', form).value, '1260,00');
    assert.equal(isThere(field('Sai da conta', form)), false, 'the payment keeps its account');
    globalThis.__INERTIA_ERRORS__ = { expense: 'A despesa está reservada em uma fatura.' };
    await submit();
    const [[method, url]] = takeCalls();
    assert.deepEqual([method, url], ['put', '/erp/financeiro/despesas/1']);
    assert.match(dialog().querySelector('[role="alert"]').textContent, /reservada em uma fatura/);
});

await test('expenses: one client is charged at a time, only for what has a receipt', async () => {
    const container = await open();
    await press('Mais', container);
    await press('Cobrar despesas do cliente');
    assert.deepEqual([...field('Cliente', dialog()).options].map(plain), [
        'Selecione…',
        'Transportes Vale do Ipê',
        'Ferrobom',
    ]);
    assert.deepEqual(checks(), [], 'nobody is chosen for the person');
    await fill(field('Cliente', dialog()), '4');
    assert.deepEqual(checks(), [true, 'off']);
    assert.match(plain(dialog()), /Conta a receber de R\$ 1\.260,00/);
    await fill(field('Cliente', dialog()), '5');
    assert.deepEqual(checks(), [true]);
    await fill(field('Vencimento', dialog()), '2027-01-10');
    assert.match(plain(dialog()), /R\$ 1\.000,00, com vencimento em 10\/01\/2027/);
    await submit();
    const [[method, url, data]] = takeCalls();
    assert.deepEqual([method, url], ['post', '/erp/financeiro/despesas/reembolsos']);
    assert.deepEqual(data, { expense_ids: [3], due_on: '2027-01-10' });
    await dismissToasts();
});

await test('expenses: inside a case there is no case to choose, and its tabs are at hand', async () => {
    const container = await open({ case_id: 8, is_case_context: true }, '/erp/juridico/cases/8/despesas');
    assert.equal(isThere(container.querySelector('main select[name="status"]')), false);
    assert.equal(control('Processo', container).getAttribute('href'), '/erp/juridico/cases/8');
    await press('Registrar despesa');
    assert.equal(isThere(field('Processo (ID)', dialog())), false);
    await fill(field('Descrição', dialog()), 'Cópias');
    await fill(field('Valor (R$)', dialog()), '20');
    await submit();
    const [[, , data]] = takeCalls();
    assert.equal(data.legal_case_id, 8);
    await dismissToasts();
});

await test('expenses: who may only look sees no way to change anything', async () => {
    const container = await open({ can_manage: false, can_log: false, accounts: [] }, undefined, ['finance.view']);
    assert.equal(isThere(control('Registrar despesa', container)), false);
    assert.equal(isThere(control('Mais', container)), false);
    await press('1 arquivo de Despesa 1', container);
    assert.match(main(container), /1 arquivo guardado/);
    assert.equal(isThere(container.querySelector('input[type="file"]')), false);
});
