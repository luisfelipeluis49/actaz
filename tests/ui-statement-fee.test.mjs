// A fee kept from the client's money says which month or instalment it pays, so that it is not billed again (#519).
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { act, installDom, mount } from './support/dom.mjs';
import { setPage } from './support/inertia-stub.mjs';

installDom();
const React = await import('react');
const alias = { '@inertiajs/react': 'tests/support/inertia-stub.mjs' };
const load = async (name) => bundle(`resources/js/pages/Erp/Finance/${name}.tsx`, `ui-519-${name}`, alias);
const { default: ClientFunds } = await load('ClientFunds');
const { default: Statement } = await load('ClientFundStatement');

const FUNDS = '/erp/financeiro/valores-de-terceiros';
const QUESTION = 'A que mês ou parcela este valor se refere?';
const calls = () => globalThis.__INERTIA_CALLS__;
const plain = (element) => element.textContent.replaceAll('\u00a0', ' ');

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
const send = (form) => act(() => form.dispatchEvent(new window.Event('submit', { bubbles: true, cancelable: true })));
const field = (root, label) => {
    const found = [...root.querySelectorAll('label')].find((element) => element.textContent.startsWith(label));
    return found && document.getElementById(found.htmlFor);
};
const options = (select) => [...select.options].map((option) => option.textContent.replaceAll('\u00a0', ' '));

const MARCH = {
    target: 'mes:2027-03',
    description: 'Honorários mensais — 03/2027',
    due_on: null,
    amount_cents: '200000',
};
const choice = (caseId, reference) => ({ case_id: caseId, contact_ids: [2], reference, sources: [MARCH] });
const receipt = (id, caseId) => ({
    id,
    contact_id: 2,
    legal_case_id: caseId,
    client_name: 'Cliente',
    origin: 'acordo',
    balance_cents: '1000000',
    gross_cents: '1000000',
    cleared_on: '2027-03-04',
});
const funds = {
    receipts: [receipt(7, 4), receipt(8, null)],
    balances: [],
    statements: [],
    authorizations: [
        { id: 21, contact_id: 2, legal_case_id: 4, kind: 'autorizacao_especial', document_reference: 'Do processo' },
        { id: 22, contact_id: 2, legal_case_id: null, kind: 'autorizacao_especial', document_reference: 'Do cliente' },
    ],
    retention_agreements: [],
    fee_titles: [],
    fee_choices: [choice(4, 'CN-4'), choice(5, 'CN-5')],
    clients: [{ id: 2, name: 'Cliente' }],
    cases: [],
    accounts: [{ id: 3, name: 'Conta', kind: 'transitoria_terceiros', active: true }],
    expenses: [],
    bank_details: [],
    can_manage: true,
};

async function builder(position, props = funds) {
    const page = await render(ClientFunds, props);
    const section = page.querySelector('section[aria-labelledby="statement-heading"]');
    await act(() => section.querySelectorAll('fieldset input[type="checkbox"]')[position].click());
    return section;
}

await test('an authorization for one case asks for the month of this case', async () => {
    const section = await builder(0);
    assert.equal(field(section, QUESTION), undefined, 'no fee, no question');
    await change(field(section, 'Honorários retidos'), '2.000,00');
    await change(field(section, 'Autorização registrada'), '21');
    const question = field(section, QUESTION);
    assert.equal(question.required, true);
    assert.deepEqual(options(question), [
        'Escolha o mês ou a parcela',
        'Honorários mensais — 03/2027 (R$ 2.000,00)',
        'Nenhum: é um valor à parte',
    ]);
    await change(question, '4|mes:2027-03');
    await send(section.querySelector('form'));
    const [[, url, data]] = calls();
    assert.deepEqual([url, data.fee_case_id, data.fee_target], [`${FUNDS}/prestacoes`, 4, 'mes:2027-03']);
    assert.equal('fee_answer' in data, false);
});

await test('an authorization for the whole client offers the months of its other cases', async () => {
    const section = await builder(0);
    await change(field(section, 'Honorários retidos'), '2.000,00');
    await change(field(section, 'Autorização registrada'), '22');
    const question = field(section, QUESTION);
    assert.match(options(question)[1], /03\/2027 · CN-4/);
    assert.match(options(question)[2], /03\/2027 · CN-5/);
    await change(question, '5|mes:2027-03');
    await send(section.querySelector('form'));
    const data = calls().at(-1)[2];
    assert.deepEqual([data.authorization_id, data.fee_case_id, data.fee_target], [22, 5, 'mes:2027-03']);
});

await test('money of no case offers the months of every case of the client, by name', async () => {
    const section = await builder(1);
    await change(field(section, 'Honorários retidos'), '2.000,00');
    const question = field(section, QUESTION);
    assert.match(options(question)[1], /03\/2027 · CN-4/);
    assert.match(options(question)[2], /03\/2027 · CN-5/);
    await change(question, 'nenhum');
    await send(section.querySelector('form'));
    const data = calls().at(-1)[2];
    assert.deepEqual([data.fee_case_id, data.fee_target], [null, 'nenhum']);
});

const agreement = (id, version, kind, from, until) => ({
    id,
    version,
    fee_kind: kind,
    valid_from: from,
    valid_until: until,
    contact_id: 2,
    legal_case_id: 4,
    case_reference: 'CN-4',
    reference: 'Contrato 1',
});

await test('the agreements in force on the day of the transfer are offered, and nobody picks one for the person', async () => {
    const agreements = [
        agreement(31, 1, 'contratual_mensal', '2027-01-01', null),
        agreement(32, 2, 'exito', '2027-02-01', null),
        agreement(33, 3, 'contratual_fixo', '2027-01-01', '2027-03-01'),
    ];
    const section = await builder(0, { ...funds, retention_agreements: agreements });
    const picker = () => field(section, 'Acordo com cláusula de retenção');
    await change(field(section, 'Data da transferência'), '2027-02-10');
    assert.equal(options(picker()).length, 4);
    assert.equal(picker().value, '', 'nothing is picked');
    assert.match(section.textContent, /Há mais de um acordo com esta cláusula em vigor/);
    await change(picker(), '33');
    await change(field(section, 'Data da transferência'), '2027-03-01');
    assert.equal(picker().value, '', 'it ended on this day');
    assert.deepEqual(options(picker()).slice(1), [
        'Contrato 1 · Contratual mensal · v1 · CN-4',
        'Contrato 1 · Êxito · v2 · CN-4',
    ]);
    await change(field(section, 'Data da transferência'), '2027-01-10');
    await change(field(section, 'Data da transferência'), '2026-12-10');
    assert.equal(picker(), undefined);
});

const STATEMENT = {
    id: 9,
    year: 2027,
    number: 1,
    contact_id: 2,
    client_name: 'Cliente',
    gross_cents: '1000000',
    fees_cents: '200000',
    expenses_cents: '0',
    tax_cents: '0',
    net_cents: '800000',
    transferred_on: '2027-03-09',
    proof_reference: 'TRF-1',
    tax_description: null,
    reversed: false,
};
const page = (question, canManage = true) =>
    render(Statement, {
        statement: STATEMENT,
        items: [],
        expenses: [],
        fee_question: question,
        can_manage: canManage,
    });

await test('an old statement says that the answer is missing and takes it', async () => {
    const container = await page({ said: null, choices: [choice(4, 'CN-4')] });
    assert.match(plain(container), /não diz a que mês ou parcela os honorários retidos se referem/);
    const question = field(container, QUESTION);
    await change(question, '4|mes:2027-03');
    await send(question.closest('form'));
    const [method, url, data] = calls().at(-1);
    assert.deepEqual([method, url], ['put', `${FUNDS}/prestacoes/9/honorario`]);
    assert.deepEqual([data.fee_case_id, data.fee_target], [4, 'mes:2027-03']);
});

await test('a reader sees the answer and no form, and a statement without the question has neither', async () => {
    const reader = await page({ said: 'Mês 03/2027', choices: [choice(4, 'CN-4')] }, false);
    assert.match(plain(reader), /Referente a: Mês 03\/2027/);
    assert.equal(field(reader, QUESTION), undefined);
    const none = await page(null);
    assert.doesNotMatch(plain(none), /O que os honorários retidos pagam/);
});
