// "Novo cliente" and "Editar", and the document field of the retention page (#519).
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { act, installDom, mount } from './support/dom.mjs';
import { setPage } from './support/inertia-stub.mjs';

installDom();
const React = await import('react');
const alias = { '@inertiajs/react': 'tests/support/inertia-stub.mjs' };
const load = async (path, name) => (await bundle(`resources/js/${path}`, name, alias)).default;
const [ClientForm, Retention] = await Promise.all([
    load('pages/Erp/Crm/ClientForm.tsx', 'ui-client-form'),
    load('pages/Erp/Finance/Retention.tsx', 'ui-retention'),
]);
const h = React.createElement;
const firm = { id: 1, name: 'Escritório Teste' };

let asked = [];
/** `known`: the contacts the server finds for a typed document. */
async function render(element, { known = [], errors } = {}) {
    installDom();
    asked = [];
    globalThis.fetch = async (url, options = {}) => {
        const body = options.body && JSON.parse(options.body);
        asked.push([url, body]);
        return {
            status: 200,
            ok: true,
            headers: new Map([['content-type', 'application/json']]),
            json: async () => (body ? { contacts: known } : { options: [] }),
        };
    };
    globalThis.__INERTIA_ERRORS__ = errors;
    const user = { id: 1, name: 'Ana Souza', email: 'ana@escritorio.test' };
    setPage({ url: '/erp', props: { auth: { user, permissions: [] }, errors: {} } });
    return mount(element);
}

const body = () => document.body.textContent;
const field = (name) => document.querySelector(`[name="${name}"]`);
const button = (label) => [...document.querySelectorAll('button')].find((b) => b.textContent.trim() === label);
const click = (element) => act(() => element.click());
const type = (name, value) =>
    act(() => {
        const element = field(name);
        Object.getOwnPropertyDescriptor(window.HTMLInputElement.prototype, 'value').set.call(element, value);
        element.dispatchEvent(new window.Event('input', { bubbles: true }));
    });
const leave = (name) =>
    act(async () => {
        field(name).dispatchEvent(new window.FocusEvent('focusout', { bubbles: true }));
        await new Promise((resolve) => setTimeout(resolve, 0));
    });
const submit = (form) => act(() => form.dispatchEvent(new window.Event('submit', { bubbles: true, cancelable: true })));
const sent = () => globalThis.__INERTIA_CALLS__.at(-1);
const questions = () => asked.filter(([url]) => url === '/erp/crm/contatos/mesmo-documento').map(([, body]) => body);

const STORED = {
    id: 7,
    revision: '2026-12-25 10:00:00|',
    contact_type: 'client',
    kind: 'company',
    name: 'Padaria Teste Ltda.',
    email: null,
    phone: null,
    contact_person: 'Joana Teste',
    document: '12.ABC.345/01DE-35',
    document_to_review: null,
    address: {
        street: 'Rua das Acácias',
        number: '10',
        complement: '',
        district: 'Centro',
        city_ibge: '3550308',
        postal_code: '01000000',
    },
    city: 'São Paulo/SP',
};

await test('new client: the cursor starts in the name, and a company adds its contact person', async () => {
    const view = await render(h(ClientForm, { firm, client: null }));
    assert.equal(document.activeElement, field('name'));
    assert.equal(field('contact_person'), null);
    await type('document', '529.982.247-25');
    await click(document.querySelector('input[name="kind"][value="company"]'));
    assert.ok(field('contact_person'));
    assert.equal(field('document').value, '', 'a CPF is not carried over to a company');
    assert.equal(field('document').getAttribute('inputmode'), 'text', 'a CNPJ may have letters');
    await view.unmount();
});

await test('new client: Enter saves, and the other button starts the next one', async () => {
    const view = await render(h(ClientForm, { firm, client: null }));
    await type('name', 'Marina Teste');
    await submit(document.querySelector('form'));
    assert.deepEqual([sent()[0], sent()[1], sent()[2].another], ['post', '/erp/crm/clientes', false]);
    await click(button('Salvar e cadastrar outro'));
    assert.equal(sent()[2].another, true);
    // The answer is this same page: it must come back empty, and keep what was typed only when it is refused.
    assert.equal(globalThis.__INERTIA_FORM_OPTIONS__.preserveState, 'errors');
    await view.unmount();
});

await test('a document that another contact has: its link, and the person decides', async () => {
    const known = [{ id: 3, name: 'Marina Antiga', contact_type: 'lead' }];
    const view = await render(h(ClientForm, { firm, client: null }), { known });
    await type('document', '529.982.247-25');
    await leave('document');
    await leave('document');
    assert.deepEqual(questions(), [{ document: '529.982.247-25', contact_id: null }]);
    const link = [...document.querySelectorAll('a')].find((a) => a.textContent === 'Marina Antiga');
    assert.equal(link.getAttribute('href'), '/erp/crm/contacts/3');
    const confirm = document.querySelector('input[type=checkbox]');
    assert.match(document.querySelector(`label[for="${confirm.id}"]`).textContent, /Salvar mesmo assim/);
    await click(confirm);
    await submit(document.querySelector('form'));
    assert.equal(sent()[2].confirm_same_document, true);
    // Another number, saved with Enter: the field was never left, and the old tick is gone.
    await type('document', '111.444.777-35');
    assert.equal(document.querySelector('input[type=checkbox]'), null);
    await submit(document.querySelector('form'));
    assert.equal(sent()[2].confirm_same_document, false);
    await view.unmount();
});

await test('edit: the stored values are there and its own document asks nothing', async () => {
    const view = await render(h(ClientForm, { firm, client: STORED }));
    assert.equal(field('document').value, '12.ABC.345/01DE-35');
    assert.equal(document.querySelector('input[role=combobox]').value, 'São Paulo/SP');
    await leave('document');
    assert.deepEqual(questions(), []);
    await click(document.querySelector('input[name="kind"][value="person"]'));
    await click(document.querySelector('input[name="kind"][value="company"]'));
    assert.equal(field('document').value, '12.ABC.345/01DE-35', 'the CNPJ comes back with its kind');
    await submit(document.querySelector('form'));
    assert.deepEqual(sent().slice(0, 2), ['put', '/erp/crm/contacts/7']);
    assert.equal(button('Salvar e cadastrar outro'), undefined);
    await view.unmount();
});

await test('edit: an old number that waits for a person is named by its last digits', async () => {
    const view = await render(h(ClientForm, { firm, client: { ...STORED, document_to_review: '••••8901' } }));
    assert.match(body(), /número antigo guardado, ••••8901/);
    await view.unmount();
});

await test('retention: a refused document is explained at its field and stays there', async () => {
    const client = (contact_id, client_name) => ({
        contact_id,
        client_name,
        last_billing_or_payment_on: null,
        contract_mandate_ended_on: null,
        retention_ends_on: null,
        tax_document_masked: null,
        tax_document_to_review: null,
    });
    const props = {
        firm,
        tax_proceeding: [false, null],
        clients: [client(4, 'Padaria Teste'), client(5, 'Marina Teste')],
        can_manage: true,
        purge_note: '',
    };
    const errors = { tax_document: 'Este CPF ou CNPJ não é válido.' };
    const view = await render(h(Retention, props), { errors });
    await type('tax_document', '11.222.333/0001-00');
    await submit(field('tax_document').closest('form'));
    assert.equal(sent()[1], '/erp/financeiro/retencao/clientes/4');
    const [first, second] = document.querySelectorAll('[name="tax_document"]');
    assert.equal(first.getAttribute('aria-invalid'), 'true');
    assert.equal(first.value, '11.222.333/0001-00');
    assert.notEqual(second.getAttribute('aria-invalid'), 'true');
    await view.unmount();
});

await test('edit: the form sends the version it was opened with, and says when it is old', async () => {
    const errors = { revision: 'Recarregue a página, confira os dados e salve de novo.' };
    const view = await render(h(ClientForm, { firm, client: STORED }), { errors });
    await submit(document.querySelector('form'));
    assert.equal(sent()[2].revision, STORED.revision);
    assert.match(document.querySelector('form [role=alert]').textContent, /Recarregue a página/);
    await view.unmount();
});
