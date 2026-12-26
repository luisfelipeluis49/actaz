// Faturamento (#519): work that cannot be billed yet, and a list that says what is paid, what is late and where it ends.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { act, installDom, mount } from './support/dom.mjs';
import { ALIAS, control, dialog, field, fill, isThere, press, signIn, takeCalls } from './support/finance.mjs';
import { EMITTED_INVOICE, invoicingProps } from './support/invoicing-props.mjs';

installDom();
const React = await import('react');
const { default: Invoicing } = await bundle('resources/js/pages/Erp/Finance/Invoicing.tsx', 'invoicing-list', ALIAS);

const URL = '/erp/financeiro/faturamento';

async function open(props = {}, shared = {}) {
    installDom();
    signIn(URL, ['finance.view', 'finance.manage'], { props: shared });
    const { container } = await mount(
        React.createElement(Invoicing, invoicingProps({ firm: { name: 'Souza Advogados' }, ...props })),
    );
    return container;
}

const plain = (element) => element.textContent.replaceAll('\u00a0', ' ');
const HOURS = {
    kind: 'tempo',
    id: 1,
    legal_case_id: 4,
    case_label: 'Horas extras',
    client_id: 7,
    client_name: 'Mário Prado',
    missing: 'contato_lead',
    done_on: '2026-12-10',
    minutes: 90,
    amount_cents: '60000',
};
const blockedCard = (container) => container.querySelector('[aria-labelledby="blocked-title"]');

await test('invoicing: work of a contact who is not a client is shown, with the way to make them one', async () => {
    const lunch = { ...HOURS, kind: 'despesa', id: 2, legal_case_id: 5, minutes: null, amount_cents: '4000' };
    const container = await open({ blocked: [HOURS, { ...HOURS, id: 3 }, lunch] });
    const card = blockedCard(container);
    assert.equal(card.querySelectorAll('li').length, 1, 'one contact, one thing to solve');
    assert.match(plain(card), /2 atividades \(.*\) e 1 despesa · R\$ 1\.240,00/);
    assert.equal(control('Abrir contato', card).getAttribute('href'), '/erp/crm/contacts/7');
    await press('Tornar cliente: Mário Prado', card);
    assert.deepEqual(takeCalls(), [], 'it asks first');
    await press('Tornar cliente', dialog());
    assert.deepEqual(takeCalls()[0].slice(0, 2), ['post', '/erp/crm/contatos/7/cliente']);
});

await test('invoicing: each other thing that is missing says where it is solved', async () => {
    const container = await open({
        can_make_client: false,
        blocked: [
            HOURS,
            { ...HOURS, id: 2, missing: 'sem_contato', client_id: null, client_name: null },
            { ...HOURS, id: 3, kind: 'despesa', missing: 'sem_comprovante', minutes: null },
        ],
        restricted_blocked: { count: 2, amount_cents: '5000' },
    });
    const card = blockedCard(container);
    assert.equal(isThere(control('Tornar cliente: Mário Prado', card)), false);
    assert.match(plain(card), /Peça a um administrador para torná-lo cliente/);
    assert.equal(control('Abrir cadastro do processo', card).getAttribute('href'), '/erp/juridico/cases/4/editar');
    assert.equal(control('Abrir despesas do processo', card).getAttribute('href'), '/erp/juridico/cases/4/despesas');
    assert.match(plain(card), /Processo restrito · 2 itens · R\$ 50,00/);
    assert.equal(isThere(blockedCard(await open())), false, 'nothing missing, nothing said');
});

const REFUND = {
    ...HOURS,
    kind: 'despesa',
    id: 9,
    minutes: null,
    missing: 'reembolso_desfeito',
    done_on: '2027-02-10',
    amount_cents: '3000',
};

await test('invoicing: an undone refund is billed apart or given up, each expense for itself', async () => {
    const container = await open({ blocked: [REFUND, { ...REFUND, id: 10, amount_cents: '1000' }] });
    const card = blockedCard(container);
    assert.equal(card.querySelectorAll('li').length, 2);
    assert.match(plain(card), /1 despesa · R\$ 30,00.*despesa de 10\/02\/2027, e esse reembolso foi desfeito/);
    await press('Cobrar diferença', card);
    assert.match(plain(card), /conta a receber de R\$ 30,00 de Mário Prado, separada da cobrança já feita/);
    await fill(field('Vencimento', card), '2027-04-10');
    await act(() =>
        card.querySelector('form').dispatchEvent(new window.Event('submit', { bubbles: true, cancelable: true })),
    );
    const [method, address, data] = takeCalls()[0];
    assert.deepEqual([method, address], ['post', '/erp/financeiro/despesas/9/diferenca']);
    assert.deepEqual([data.amount_cents, data.due_on], ['3000', '2027-04-10']);

    await press('Não cobrar a diferença de R$\u00a010,00', card);
    assert.deepEqual(takeCalls(), [], 'it asks first');
    assert.match(plain(dialog()), /O escritório fica com este custo/);
    await press('Não cobrar', dialog());
    const [, giveUp, said] = takeCalls()[0];
    assert.deepEqual([giveUp, said], ['/erp/financeiro/despesas/10/diferenca/desistencia', { amount_cents: '1000' }]);
});

await test('invoicing: every refusal of a difference is read in its form', async () => {
    const card = blockedCard(await open({ blocked: [REFUND] }));
    await press('Cobrar diferença', card);
    // The server answers on a field that the form does not have.
    globalThis.__INERTIA_ERRORS__ = { category_id: 'A categoria de reembolso está inativa.' };
    const form = card.querySelector('form');
    await act(() => form.dispatchEvent(new window.Event('submit', { bubbles: true, cancelable: true })));
    globalThis.__INERTIA_ERRORS__ = undefined;
    assert.match(plain(card.querySelector('[role="alert"]') ?? card), /A categoria de reembolso está inativa/);
});

const listed = (more) => ({ ...EMITTED_INVOICE, payment_state: 'aberta', outstanding_cents: '100000', ...more });

await test('invoicing: the list says what is paid, what is late and what is still missing', async () => {
    const container = await open({
        invoices: [
            listed({ id: 1, payment_state: 'paga', outstanding_cents: '0' }),
            listed({ id: 2, payment_state: 'vencida', due_on: '2026-12-20' }),
            listed({ id: 3, payment_state: 'parcial', outstanding_cents: '40000' }),
        ],
    });
    const rows = [...container.querySelectorAll('tbody tr')].map(plain);
    assert.match(rows[0], /Paga/);
    assert.equal(rows[0].includes('Emitida'), false);
    assert.match(rows[1], /Vencida/);
    assert.match(rows.join(' '), /R\$ 400,00/);
});

await test('invoicing: a long list has pages, and the filters stay with them', async () => {
    const filters = { status: 'vencida', client_id: null, q: 'prado', month: null };
    const pages = { page: 2, per_page: 25, total: 60 };
    const container = await open({ invoices: [listed({})], pages, filters });
    const links = [...container.querySelectorAll('a')].map((link) => link.getAttribute('href') ?? '');
    const next = links.find((href) => href.includes('page=3'));
    assert.match(next, /status=vencida/);
    assert.match(next, /q=prado/);
    const single = await open({ invoices: [listed({})] });
    assert.equal(single.innerHTML.includes('page=2'), false);
});

await test('invoicing: a client is searched by name', async () => {
    const container = await open({ invoices: [listed({})] });
    assert.equal(plain(container).includes('ID'), false, 'no internal number');
    const search = container.querySelector('input[type="search"]');
    await fill(search, 'Prado');
    search.form?.dispatchEvent(new window.Event('submit', { bubbles: true, cancelable: true }));
    const [method, url, data] = takeCalls().at(-1);
    assert.deepEqual([method, url, data.q], ['get', URL, 'Prado']);
});

await test('invoicing: what the server says after an issue is announced on the page', async () => {
    const status = 'Fatura emitida e liberada no portal. O cliente ainda não foi avisado.';
    const container = await open({}, { status });
    const said = [...container.ownerDocument.querySelectorAll('[role="status"]')].map(plain);
    assert.ok(
        said.some((words) => words.includes(status)),
        JSON.stringify(said),
    );
});
