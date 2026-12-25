// Who pays a fee, and what a public body withholds from it (#479).
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { act, installDom, mount } from './support/dom.mjs';
import { setPage } from './support/inertia-stub.mjs';
import { EMITTED_INVOICE, invoicingProps, PARTIES } from './support/invoicing-props.mjs';

installDom();
const React = await import('react');
const alias = { '@inertiajs/react': 'tests/support/inertia-stub.mjs' };
const load = async (path) => await bundle(`resources/js/${path}.tsx`, `ui-479-${path.replaceAll('/', '-')}`, alias);
const Invoicing = (await load('pages/Erp/Finance/Invoicing')).default;
const InvoiceClient = (await load('pages/Erp/Finance/InvoiceClient')).default;

const NOTE = 'Órgão público federal: retém 4,8% de IRRF e 1% de CSLL sobre os honorários.';
const WARNING = /Conferir retenções aplicáveis a órgão público pagador/;
const DRAFT = { ...EMITTED_INVOICE, status: 'rascunho', invoice_number: null, issued_on: null, due_on: null };
const UNKNOWN = {
    has_cnpj: false,
    revision: null,
    public_body_level: null,
    federal_state_company: null,
    csll_agreement: null,
};
const UNION = { ...UNKNOWN, has_cnpj: true, revision: '2027-06-05 12:00:00-03', public_body_level: '1' };
const CALCULATED = {
    gross_cents: '1000000',
    irrf_cents: '48000',
    csll_cents: '10000',
    iss_cents: '0',
    net_cents: '942000',
    missing_answer: null,
    contributions_from: null,
    typed_field: 'orgao_publico',
    typed_withheld_cents: null,
    public_body_payer: true,
    withholding_notes: [NOTE],
    asks_payer: true,
    payer: UNION,
};

async function show(Component, props, errors) {
    installDom();
    setPage({ url: '/erp', props: { auth: { user: { id: 1, name: 'Ana' }, permissions: ['finance.manage'] } } });
    globalThis.__INERTIA_ERRORS__ = undefined;
    globalThis.__INERTIA_FORM_ERRORS__ = errors;
    return mount(React.createElement(Component, props));
}

const draftProps = (preview) => ({
    firm: { name: 'Escritório' },
    ...invoicingProps({
        invoices: [DRAFT],
        drafts: { 42: [] },
        withholding_previews: { 42: { ...CALCULATED, ...preview } },
    }),
});
const draft = (preview, errors) => show(Invoicing, draftProps(preview), errors);
const formOf = (view) => view.container.querySelector('form[aria-label="Quem paga"]');
const box = (view) => view.container.querySelector('[aria-label^="Prévia das retenções"]').textContent;

function choose(select, value) {
    return act(() => {
        select.value = value;
        select.dispatchEvent(new window.Event('change', { bubbles: true }));
    });
}

await test('the rule takes the place of the warning, on the draft and for the client', async () => {
    const calculated = await draft({});
    assert.match(box(calculated), /retém 4,8% de IRRF/);
    assert.doesNotMatch(box(calculated), WARNING);
    await calculated.unmount();

    const typed = await draft({ withholding_notes: [], irrf_cents: null, csll_cents: null });
    assert.match(box(typed), WARNING);
    await typed.unmount();

    const client = {
        ...EMITTED_INVOICE,
        number: '2027/000001',
        description: 'Honorários',
        autonomous: false,
        total_minutes: 60,
        public_body_payer: true,
    };
    const ruled = { ...client, withholding_basis: NOTE, irrf_rate_bps: 480 };
    const page = await show(InvoiceClient, { invoice: ruled, items: [], parties: PARTIES, payment: null });
    assert.match(page.container.textContent, /IRRF retido \(4,8%\)/);
    assert.match(page.container.textContent, /Órgão público federal/);
    assert.doesNotMatch(page.container.textContent, WARNING);
    await page.unmount();

    const exempt = { ...ruled, irrf_cents: '0', csll_cents: '0', is_exempt: true };
    const simples = await show(InvoiceClient, { invoice: exempt, items: [], parties: PARTIES, payment: null });
    assert.doesNotMatch(simples.container.textContent, /IRRF retido|CSLL retida/, 'nothing is withheld, so no lines');
    await simples.unmount();

    const older = await show(InvoiceClient, {
        invoice: { ...client, withholding_basis: null },
        items: [],
        parties: PARTIES,
        payment: null,
    });
    assert.match(older.container.textContent, /IRRF retido \(1,5%\)/);
    assert.doesNotMatch(older.container.textContent, WARNING, 'a reminder for the firm is not for the client');
    await older.unmount();
});

await test('the draft asks who pays, the CNPJ, and the agreement of a state or city only', async () => {
    const view = await draft({ payer: UNKNOWN, withholding_notes: [], missing_answer: 'Informe em "Quem paga"' });
    const form = formOf(view);
    const [payer] = form.querySelectorAll('select');
    assert.equal(form.querySelectorAll('select').length, 1);
    assert.equal(form.querySelector('button').disabled, true, 'nothing is chosen for the person');
    await choose(payer, '4');
    const agreement = form.querySelectorAll('select')[1];
    assert.equal(agreement.value, '', 'the agreement is never assumed');
    await choose(agreement, 'sim');
    await choose(payer, '2');
    assert.equal(form.querySelectorAll('select')[1].value, '', 'another government, another answer');
    await choose(form.querySelectorAll('select')[1], 'nao');
    const document = form.querySelector('input');
    await act(() => {
        Reflect.set(window.HTMLInputElement.prototype, 'value', '99999999000191', document);
        document.dispatchEvent(new window.Event('input', { bubbles: true }));
    });
    await act(() => form.dispatchEvent(new window.Event('submit', { bubbles: true, cancelable: true })));
    const call = JSON.stringify(globalThis.__INERTIA_CALLS__.at(-1));
    assert.match(call, /faturamento\/clientes\/\d+\/pagador/);
    assert.match(call, /"payer":"2","csll_agreement":"nao","document":"99999999000191","revision":""/);
    await choose(payer, 'estatal_federal');
    assert.equal(form.querySelectorAll('select').length, 1);
    await view.unmount();
});

await test('an answered payer is closed behind its answer, and a refusal is shown at the field', async () => {
    const known = await draft({ payer: { ...UNION, public_body_level: '0', federal_state_company: true } });
    const summary = formOf(known).closest('details').querySelector('summary');
    assert.match(summary.textContent, /Quem paga: Empresa estatal federal/);
    assert.equal(formOf(known).querySelector('input'), null, 'the CNPJ is stored');
    await act(() => formOf(known).dispatchEvent(new window.Event('submit', { bubbles: true, cancelable: true })));
    const call = JSON.stringify(globalThis.__INERTIA_CALLS__.at(-1));
    assert.match(call, /"revision":"2027-06-05 12:00:00-03"/, 'the answer is for the data on the page');
    await known.unmount();

    const old = await draft({ payer: { ...UNION, public_body_level: '0' } });
    assert.equal(formOf(old).closest('details'), null, 'an old "no" never said whether the Union owns the company');
    assert.equal(formOf(old).querySelector('select').value, '');
    await old.unmount();

    const refused = await draft({ payer: UNKNOWN }, { document: 'Informe um CPF ou CNPJ válido.' });
    assert.equal(formOf(refused).querySelector('input').getAttribute('aria-invalid'), 'true');
    await refused.unmount();

    const stale = await draft({});
    const message = 'Os dados deste cliente mudaram depois que você abriu esta página.';
    globalThis.__INERTIA_ERRORS__ = { payer: message };
    await act(() => formOf(stale).dispatchEvent(new window.Event('submit', { bubbles: true, cancelable: true })));
    const newer = { ...UNION, revision: '2027-06-05 12:01:00-03', public_body_level: null };
    await stale.rerender(React.createElement(Invoicing, draftProps({ payer: newer })));
    assert.equal(formOf(stale).closest('details'), null, 'the newer data has no answer');
    assert.match(formOf(stale).textContent, new RegExp(message), 'the reason stays when the fields move');
    await stale.unmount();

    const simples = await draft({ asks_payer: false });
    assert.equal(formOf(simples), null);
    await simples.unmount();
});
