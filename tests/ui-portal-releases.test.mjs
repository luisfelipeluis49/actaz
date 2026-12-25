// What the firm shows in the client portal (#519): documents of a case, and issued invoices.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { act, installDom, mount } from './support/dom.mjs';
import { setPage } from './support/inertia-stub.mjs';

installDom();
const React = await import('react');
const alias = { '@inertiajs/react': 'tests/support/inertia-stub.mjs' };
const load = async (path) => await bundle(`resources/js/${path}.tsx`, `ui-519-${path.replaceAll('/', '-')}`, alias);
const { ReleasedFiles } = await load('components/portal/ReleasedFiles');
const PortalReleases = (await load('components/law/cases/PortalReleases')).default;
const { InvoicePortalChoice } = await load('components/finance/InvoicePortalChoice');
const PortalInvoices = (await load('pages/Portal/Invoices')).default;

const RELEASED = {
    id: 4,
    name: 'Petição inicial',
    released_at: '2027-03-03T15:00:00Z',
    released_by: 'Ana',
    first_downloaded_at: null,
    has_newer_version: false,
};
const PUBLIC_ID = 'a'.repeat(32);

async function show(Component, props, page = {}) {
    installDom();
    setPage({ url: '/portal', props: page });
    globalThis.__INERTIA_FORM_ERRORS__ = undefined;
    globalThis.__INERTIA_ERRORS__ = undefined;
    await mount(React.createElement(Component, props));
}

const button = (name) => [...document.querySelectorAll('button')].find((item) => item.textContent.trim() === name);
const click = (name) => act(async () => button(name).click());

const releases = (extra) => ({ caseId: 7, portalEnabled: true, released: [], options: [], ...extra });

await test('the client downloads a released document through its random id', async () => {
    const files = [{ id: PUBLIC_ID, name: 'Contrato', format: 'PDF', released_at: '2027-03-03T15:00:00Z' }];
    await show(ReleasedFiles, { files });
    const link = document.querySelector('a');
    assert.equal(link.getAttribute('href'), `/portal/arquivos/${PUBLIC_ID}/download`);
    assert.match(link.getAttribute('aria-label'), /Contrato/);
    assert.match(document.body.textContent, /03\/03\/2027.*PDF/);
});

await test('choosing a document fills in its title, which can be changed before the release', async () => {
    await show(PortalReleases, releases({ options: [{ id: 9, title: 'Petição (estratégia)' }] }));
    await click('Liberar documento');
    const select = document.querySelector('select');
    await act(async () => {
        select.value = '9';
        select.dispatchEvent(new window.Event('change', { bubbles: true }));
    });
    assert.equal(document.querySelector('input').value, 'Petição (estratégia)');
    await act(async () => {
        document.querySelector('form').dispatchEvent(new window.Event('submit', { bubbles: true, cancelable: true }));
    });
    assert.deepEqual(globalThis.__INERTIA_CALLS__, [
        ['post', '/erp/juridico/cases/7/portal/documentos', { vault_document_id: '9', name: 'Petição (estratégia)' }],
    ]);
});

await test('staff see who released a document, whether it was downloaded, and take it back with one click', async () => {
    await show(PortalReleases, releases({ released: [RELEASED] }));
    assert.match(document.body.textContent, /Liberado em 03\/03\/2027.* por Ana/);
    assert.match(document.body.textContent, /ainda não baixou/);
    assert.doesNotMatch(document.body.textContent, /versão mais nova|portal deste processo está desligado/);
    await click('Retirar');
    assert.deepEqual(globalThis.__INERTIA_CALLS__, [['delete', '/erp/juridico/cases/7/portal/documentos/4']]);
});

await test('a newer version and a portal that is off are said', async () => {
    const released = [{ ...RELEASED, has_newer_version: true, first_downloaded_at: '2027-03-04T15:00:00Z' }];
    await show(PortalReleases, releases({ released, portalEnabled: false }));
    assert.match(document.body.textContent, /primeira vez em 04\/03\/2027/);
    assert.match(document.body.textContent, /versão mais nova/);
    assert.match(document.body.textContent, /está desligado/);
});

await test('an issued invoice is shown and hidden with one click', async () => {
    const url = '/erp/financeiro/faturamento/42/portal';
    await show(InvoicePortalChoice, { portal: { url, shown_since: null, can_show: true } });
    await click('Mostrar no portal do cliente');
    assert.deepEqual(globalThis.__INERTIA_CALLS__, [['put', url, { show_in_portal: true }]]);
    await show(InvoicePortalChoice, { portal: { url, shown_since: '2027-03-03T15:00:00Z', can_show: false } });
    await click('Retirar do portal');
    assert.deepEqual(globalThis.__INERTIA_CALLS__, [['put', url, { show_in_portal: false }]]);
    await show(InvoicePortalChoice, { portal: { url, shown_since: null, can_show: false } });
    assert.equal(document.querySelector('button'), null);
});

await test('the refusal of the server is shown at the invoice', async () => {
    const errors = { show_in_portal: 'Esta fatura cobra um processo em segredo de justiça.' };
    await show(InvoicePortalChoice, { portal: { url: '/x', shown_since: null, can_show: true } }, { errors });
    assert.match(document.querySelector('[role="alert"]').textContent, /segredo de justiça/);
});

await test('the list of the client says in plain words how each invoice stands', async () => {
    const invoice = (state, number) => ({
        public_id: `${number}`.repeat(32),
        number: `2027/00000${number}`,
        issued_on: '2027-03-01',
        due_on: '2027-03-31',
        net_cents: '35000',
        state,
        open_cents: state === 'vencida' ? '12000' : null,
    });
    const invoices = ['aberta', 'vencida', 'paga', 'cancelada'].map((state, index) => invoice(state, index + 1));
    await show(PortalInvoices, { firm: { name: 'Escritório' }, contact_name: 'Ana', invoices });
    const cards = [...document.querySelectorAll('article')];
    const words = [/Em aberto/, /Vencida/, /Paga/, /Cancelada/];
    assert.equal(cards.length, 4);
    cards.forEach((card, index) => assert.match(card.textContent, words[index]));
    assert.match(cards[0].textContent, /31\/03\/2027.*R\$\s*350,00/);
    assert.doesNotMatch(cards[0].textContent, /Falta pagar/);
    assert.match(cards[1].textContent, /Falta pagar\s*R\$\s*120,00/);
    assert.equal(cards[0].querySelector('a').getAttribute('href'), `/portal/faturas/${'1'.repeat(32)}`);
});
