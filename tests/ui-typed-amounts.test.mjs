// An amount that is not clear is refused at its field and never sent, on client funds and the budget (#494).
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { act, installDom, mount } from './support/dom.mjs';
import { setPage } from './support/inertia-stub.mjs';

installDom();
const React = await import('react');
const alias = { '@inertiajs/react': 'tests/support/inertia-stub.mjs' };
const load = async (name) => bundle(`resources/js/pages/Erp/Finance/${name}.tsx`, `ui-494-${name}`, alias);
const { default: ClientFunds } = await load('ClientFunds');
const { default: Budget } = await load('Budget');
const { optionalCents, parseBrlCents } = await bundle(
    'resources/js/components/finance/part-b/money.ts',
    'ui-494-money',
);

const UNCLEAR = 'Informe um valor em reais, como 1.500,00.';
const FUNDS = '/erp/financeiro/valores-de-terceiros';
const calls = () => globalThis.__INERTIA_CALLS__;

async function render(Page, props) {
    installDom();
    setPage({ url: '/erp', props: { auth: { user: { id: 1, name: 'Ana' }, permissions: ['finance.manage'] } } });
    globalThis.__INERTIA_ERRORS__ = undefined;
    globalThis.__INERTIA_FORM_ERRORS__ = undefined;
    const view = await mount(React.createElement(Page, { firm: { name: 'Escritório' }, ...props }));
    return view.container;
}

async function change(element, value) {
    await act(() => {
        Reflect.set(Object.getPrototypeOf(element), 'value', value, element);
        element.dispatchEvent(new window.Event('input', { bubbles: true }));
        element.dispatchEvent(new window.Event('change', { bubbles: true }));
    });
}
const leave = (input) => act(() => input.dispatchEvent(new window.Event('focusout', { bubbles: true })));
const send = (form) => act(() => form.dispatchEvent(new window.Event('submit', { bubbles: true, cancelable: true })));
const field = (root, label) => {
    const found = [...root.querySelectorAll('label')].find((element) => element.textContent.startsWith(label));
    return document.getElementById(found.htmlFor);
};
const errorOf = (input) => document.getElementById(input.getAttribute('aria-describedby') ?? '')?.textContent;

const RECEIPT = { id: 7, contact_id: 2, legal_case_id: null, client_name: 'Cliente', origin: 'acordo' };
const funds = {
    receipts: [{ ...RECEIPT, balance_cents: '1000000', gross_cents: '1000000', cleared_on: '2027-01-04' }],
    balances: [],
    statements: [],
    authorizations: [],
    retention_agreements: [],
    fee_titles: [],
    fee_choices: [],
    clients: [{ id: 2, name: 'Cliente' }],
    cases: [],
    accounts: [{ id: 3, name: 'Conta', kind: 'transitoria_terceiros', active: true }],
    expenses: [],
    bank_details: [],
    can_manage: true,
};

await test('a dot only groups thousands', () => {
    for (const unclear of ['500.00', '1.5', '1.50,00', '10,005', '-10,00', '1e3', 'abc']) {
        assert.equal(parseBrlCents(unclear), null, unclear);
        assert.equal(optionalCents(unclear), null, unclear);
    }
    assert.equal(optionalCents('1.500,00'), '150000');
    assert.equal(optionalCents(' '), '0');
});

await test('a receipt with an unclear amount or zero stays on the page', async () => {
    const page = await render(ClientFunds, funds);
    const form = page.querySelector('section[aria-labelledby="receipt-heading"] form');
    const amount = field(form, 'Valor recebido');
    for (const unclear of ['500.00', 'abc', '']) {
        await change(amount, unclear);
        await send(form);
        assert.equal(errorOf(amount), UNCLEAR, unclear);
        assert.equal(document.activeElement, amount, unclear);
        assert.equal(calls().length, 0, unclear);
    }
    await change(amount, '0,00');
    await send(form);
    assert.equal(errorOf(amount), 'Informe um valor maior que zero.');
    assert.equal(calls().length, 0);
    await change(amount, '500,00');
    await send(form);
    const [[method, url, data]] = calls();
    assert.deepEqual([method, url, data.gross_cents], ['post', `${FUNDS}/recebimentos`, '50000']);
    assert.equal(errorOf(amount), undefined);
});

await test('an unclear fee or tax of a statement is never sent as zero', async () => {
    const page = await render(ClientFunds, funds);
    const section = page.querySelector('section[aria-labelledby="statement-heading"]');
    const form = section.querySelector('form');
    const fee = field(form, 'Honorários retidos');
    const tax = field(form, 'Tributo retido');
    await act(() => section.querySelector('fieldset input[type="checkbox"]').click());
    const totals = () => section.querySelector('[aria-live="polite"]').textContent.replaceAll('\u00a0', ' ');
    assert.match(totals(), /Líquido a repassar: R\$ 10\.000,00/);
    await change(fee, '500.00');
    assert.match(totals(), /Honorários: — .*Líquido a repassar: —/, 'no total looks final while the fee is unclear');
    await leave(fee);
    assert.equal(errorOf(fee), UNCLEAR, 'said when the person leaves the field');
    await change(tax, 'x');
    await send(form);
    assert.equal(errorOf(tax), UNCLEAR);
    assert.equal(calls().length, 0);

    assert.equal(document.activeElement, fee);
    await change(fee, '1.500,00');
    await change(tax, '');
    assert.match(totals(), /Líquido a repassar: R\$ 8\.500,00/);
    await send(form);
    const [[, url, data]] = calls();
    assert.deepEqual([url, data.fee_cents, data.tax_cents], [`${FUNDS}/prestacoes`, '150000', '0']);
});

await test('the budget marks the unclear cells and saves nothing until they are right', async () => {
    const page = await render(Budget, {
        year: 2027,
        lines: [],
        budgets: [],
        categories: [{ id: 1, name: 'Aluguel', nature: 'despesa', active: true }],
        can_manage: true,
        recognition: 'caixa',
        legal_form: 'sociedade',
        personal_expenses: '0',
    });
    const january = document.getElementById('budget-1:1');
    const february = document.getElementById('budget-1:2');
    const form = january.closest('form');
    await change(january, '500.00');
    assert.equal(january.getAttribute('aria-invalid'), null, 'not while the person is still typing');
    await send(form);
    assert.equal(calls().length, 0);
    assert.equal(january.getAttribute('aria-invalid'), 'true');
    assert.equal(errorOf(january), UNCLEAR);
    assert.match(page.textContent, /O orçamento não foi salvo\. Corrija os campos marcados\./);
    assert.equal(document.activeElement, january);

    await change(january, '500,00');
    assert.doesNotMatch(page.textContent, /não foi salvo/);
    await change(february, '1.');
    assert.equal(february.getAttribute('aria-invalid'), null, 'a cell is marked only after a try to save');
    await change(february, '');
    await send(form);
    assert.equal(calls().length, 1);
    const [[, , { lines }]] = calls();
    assert.deepEqual(
        lines.slice(0, 3).map((line) => line.planned_cents),
        ['50000', '0', '0'],
    );
});

/** An answer of the server to the cents, for example an amount beyond the limit, shows at the same field. */
await test('the answer of the server shows at the field', async () => {
    const page = await render(ClientFunds, funds);
    const form = page.querySelector('section[aria-labelledby="receipt-heading"] form');
    const amount = field(form, 'Valor recebido');
    globalThis.__INERTIA_ERRORS__ = { gross_cents: 'Valor alto demais.' };
    await change(amount, '99999999999999999999');
    await send(form);
    assert.equal(calls().length, 1);
    assert.equal(errorOf(amount), 'Valor alto demais.');
});

const CLOSED = 'Junho de 2027 está fechado. Use uma data de um mês aberto.';
const alerts = (root) => [...root.querySelectorAll('[role="alert"]')].map((element) => element.textContent);

await test('a refused date shows at its field, and any other refusal shows in the form', async () => {
    const page = await render(ClientFunds, funds);
    const receipt = page.querySelector('section[aria-labelledby="receipt-heading"] form');
    await change(field(receipt, 'Valor recebido'), '500,00');
    globalThis.__INERTIA_ERRORS__ = { cleared_on: CLOSED, account_id: 'Escolha uma conta ativa.' };
    await send(receipt);
    assert.equal(errorOf(field(receipt, 'Crédito compensado em')), CLOSED);
    assert.ok(alerts(receipt).includes('Escolha uma conta ativa.'));
    assert.equal(alerts(receipt).filter((said) => said.includes(CLOSED)).length <= 1, true, 'said once');

    const statement = page.querySelector('section[aria-labelledby="statement-heading"]');
    await act(() => statement.querySelector('fieldset input[type="checkbox"]').click());
    globalThis.__INERTIA_ERRORS__ = { transferred_on: CLOSED, receipt_ids: 'Escolha recebimentos do mesmo cliente.' };
    await send(statement.querySelector('form'));
    assert.equal(errorOf(field(statement, 'Data da transferência')), CLOSED);
    assert.ok(alerts(statement).includes('Escolha recebimentos do mesmo cliente.'));
});
