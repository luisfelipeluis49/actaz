// The federal tax that a client withholds, typed by a person (#485).
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { act, installDom, mount } from './support/dom.mjs';
import { setPage } from './support/inertia-stub.mjs';
import { EMITTED_INVOICE, invoicingProps } from './support/invoicing-props.mjs';

installDom();
const React = await import('react');
const alias = { '@inertiajs/react': 'tests/support/inertia-stub.mjs' };
const load = async (path) => await bundle(`resources/js/${path}.tsx`, `ui-485-${path.replaceAll('/', '-')}`, alias);
const Invoicing = (await load('pages/Erp/Finance/Invoicing')).default;
const InvoiceClient = (await load('pages/Erp/Finance/InvoiceClient')).default;
const { WithholdingSection, WithholdingTotalsSection } = await load('components/finance/part-a/books/BooksTables');
const { PreviewAmounts } = await load('components/finance/part-b/NfsePreviewFields');

const calls = () => globalThis.__INERTIA_CALLS__;

async function show(Component, props, errors) {
    installDom();
    setPage({ url: '/erp', props: { auth: { user: { id: 1, name: 'Ana' }, permissions: ['finance.manage'] } } });
    globalThis.__INERTIA_ERRORS__ = undefined;
    globalThis.__INERTIA_FORM_ERRORS__ = errors;
    return mount(React.createElement(Component, props));
}

const DRAFT = { ...EMITTED_INVOICE, status: 'rascunho', invoice_number: null, issued_on: null, due_on: null };
const BEFORE = {
    gross_cents: '1000000',
    irrf_cents: '15000',
    csll_cents: null,
    iss_cents: '0',
    net_cents: '985000',
    missing_answer: null,
    contributions_from: '2027-03-01',
    typed_field: 'contribuicoes',
    typed_withheld_cents: null,
};
const TYPED = { ...BEFORE, net_cents: '938500', typed_withheld_cents: '46500' };
const PUBLIC = { ...TYPED, irrf_cents: null, public_body_payer: true, typed_field: 'orgao_publico' };

const draftProps = (preview) => ({
    firm: { name: 'Escritório' },
    ...invoicingProps({ invoices: [DRAFT], drafts: { 42: [] }, withholding_previews: { 42: preview } }),
});
const draft = (preview, errors) => show(Invoicing, draftProps(preview), errors);
const formOf = (view) => view.container.querySelector('form[aria-label="Valor retido digitado"]');
const box = (view) => view.container.querySelector('[aria-label^="Prévia das retenções"]').textContent;

await test('the field starts empty, fills in nothing and sends the text as typed', async () => {
    const view = await draft(BEFORE);
    const input = formOf(view).querySelector('input');
    assert.equal(input.value, '');
    assert.equal(input.placeholder, '');
    assert.match(formOf(view).textContent, /PIS, COFINS e CSLL que o cliente vai reter/);
    // The hint says what a company still withholds, and never an amount.
    assert.match(formOf(view).textContent, /4,65% \(CSLL 1%, COFINS 3% e PIS 0,65%\)/);
    assert.doesNotMatch(formOf(view).textContent, /R\$\s*\d/);
    await act(() => {
        Reflect.set(window.HTMLInputElement.prototype, 'value', '1.465,00', input);
        input.dispatchEvent(new window.Event('input', { bubbles: true }));
    });
    await act(() => formOf(view).dispatchEvent(new window.Event('submit', { bubbles: true, cancelable: true })));
    const call = calls().at(-1);
    assert.match(JSON.stringify(call), /faturamento\/42\/retencao-digitada/);
    assert.match(JSON.stringify(call), /"typed_withheld_brl":"1\.465,00"/);
    assert.match(JSON.stringify(call), /"typed_withheld_kind":"contribuicoes"/, 'what the label says');
    await view.unmount();
});

await test('a refusal stays beside the field, and nothing to type hides it', async () => {
    const refused = await draft(BEFORE, { typed_withheld_brl: 'Informe o valor em reais' });
    assert.match(formOf(refused).textContent, /Informe o valor em reais/);
    assert.equal(formOf(refused).querySelector('input').getAttribute('aria-invalid'), 'true');
    await refused.unmount();

    const none = await draft({ ...BEFORE, typed_field: null });
    assert.equal(formOf(none), null);
    await none.unmount();

    // A stored amount that no longer applies keeps its field, or nobody could erase it.
    const stale = await draft({ ...TYPED, typed_field: 'nao_se_aplica', net_cents: null, missing_answer: 'Apague' });
    assert.equal(formOf(stale).querySelector('input').value, '465,00');
    assert.match(formOf(stale).textContent, /Apague/);
    await stale.unmount();
});

await test('an amount that is not saved stops the issue, at its field', async () => {
    const view = await draft(TYPED);
    const input = formOf(view).querySelector('input');
    const type = (text) =>
        act(() => {
            Reflect.set(window.HTMLInputElement.prototype, 'value', text, input);
            input.dispatchEvent(new window.Event('input', { bubbles: true }));
        });
    const issue = [...view.container.querySelectorAll('button')].find((b) => b.textContent.trim().startsWith('Emitir'));
    const press = () =>
        act(() => issue.form.dispatchEvent(new window.Event('submit', { bubbles: true, cancelable: true })));
    const issued = () => calls().filter(([, url]) => url.endsWith('/emissao')).length;
    const before = issued();
    for (const text of ['600,00', '']) {
        await type(text);
        await press();
        assert.equal(issued(), before);
        const said = document.getElementById(`${input.id}-error`);
        assert.equal(said.textContent, 'Salve ou apague o valor retido antes de emitir.');
        assert.equal(said.getAttribute('role'), 'alert');
        assert.match(input.getAttribute('aria-describedby'), new RegExp(said.id));
        assert.equal(document.activeElement === input, true, 'the focus is at the field');
        assert.equal(issue.disabled, false, 'the keyboard still reaches the button');
    }
    await type('465,00');
    assert.equal(input.getAttribute('aria-invalid'), null, 'the saved amount is back');
    await press();
    assert.equal(issued(), before + 1);
    await view.unmount();
});

await test('after a stopped issue, the reason of a refused save is still shown', async () => {
    const view = await draft(TYPED);
    const input = formOf(view).querySelector('input');
    const type = (text) =>
        act(() => {
            Reflect.set(window.HTMLInputElement.prototype, 'value', text, input);
            input.dispatchEvent(new window.Event('input', { bubbles: true }));
        });
    const send = (form) =>
        act(() => form.dispatchEvent(new window.Event('submit', { bubbles: true, cancelable: true })));
    const said = () => document.getElementById(`${input.id}-error`).textContent;
    const issue = [...view.container.querySelectorAll('button')].find((b) => b.textContent.startsWith('Emitir'));
    await type('9.990,00');
    await send(issue.form);
    assert.equal(said(), 'Salve ou apague o valor retido antes de emitir.');
    globalThis.__INERTIA_ERRORS__ = { typed_withheld_brl: 'Precisa ser menor que os honorários' };
    await send(formOf(view));
    assert.equal(said(), 'Precisa ser menor que os honorários');
    await type('600,00');
    assert.equal(said(), 'Salve ou apague o valor retido antes de emitir.', 'the reason was about the old text');
    globalThis.__INERTIA_ERRORS__ = undefined;
    await view.unmount();
});

/** A refused request keeps the page as it is and only brings the new data, for example after a change in another tab. */
await test('the issue follows what is saved now, not what was saved when the page opened', async () => {
    const view = await draft(TYPED);
    const refresh = (preview) => view.rerender(React.createElement(Invoicing, draftProps(preview)));
    const press = () => {
        const issue = [...view.container.querySelectorAll('button')].find((b) => b.textContent.startsWith('Emitir'));
        return act(() => issue.form.dispatchEvent(new window.Event('submit', { bubbles: true, cancelable: true })));
    };
    const issued = () => calls().filter(([, url]) => url.endsWith('/emissao')).length;

    await refresh({ ...TYPED, typed_withheld_cents: '60000', net_cents: '925000' });
    assert.equal(formOf(view).querySelector('input').value, '465,00');
    await press();
    assert.equal(issued(), 0, 'the page shows 465,00 but 600,00 is saved');
    assert.match(formOf(view).textContent, /Salve ou apague o valor retido antes de emitir/);

    await refresh({ ...BEFORE, typed_field: null });
    assert.equal(formOf(view), null);
    await press();
    assert.equal(issued(), 1, 'a field that went away does not hold the invoice back');
    await view.unmount();
});

await test('the field says beforehand that the note cannot come from ActaZ', async () => {
    for (const field of ['contribuicoes', 'orgao_publico']) {
        const view = await draft({ ...BEFORE, typed_field: field });
        assert.match(formOf(view).textContent, /mesmo zero, a NFS-e desta fatura não pode ser emitida pelo ActaZ/);
        await view.unmount();
    }
    const body = await draft({ ...BEFORE, typed_field: 'orgao_publico' });
    assert.match(formOf(body).textContent, /IRRF, CSLL, PIS e COFINS que o órgão público vai reter/);
    await body.unmount();
});

await test('the draft says that a person typed the amount, and what it replaces', async () => {
    const company = await draft(TYPED);
    assert.equal(formOf(company).querySelector('input').value, '465,00');
    assert.match(box(company), /IRRFR\$\s150,00Tributos federais retidos \(valor digitado\)R\$\s465,00/);
    assert.match(box(company), /R\$\s9\.385,00/);
    assert.match(box(company), /digitado por uma pessoa/);
    assert.doesNotMatch(box(company), /Não calculada|CSLL que o ActaZ/);
    await company.unmount();

    const body = await draft(PUBLIC);
    assert.match(box(body), /no lugar do IRRF e da CSLL que o ActaZ calcularia/);
    assert.doesNotMatch(box(body), /IRRFR\$|CSLLR\$|Não calculada/);
    assert.match(formOf(body).textContent, /entra no lugar do IRRF e da CSLL/);
    await body.unmount();

    const zero = await draft({ ...TYPED, typed_withheld_cents: '0' });
    assert.equal(formOf(zero).querySelector('input').value, '0,00');
    assert.match(box(zero), /valor digitado\)R\$\s0,00/);
    await zero.unmount();
});

await test('the invoice list and the client page say that the amount was typed', async () => {
    const typed = { csll_cents: null, typed_withheld_cents: '46500' };
    const list = await show(Invoicing, {
        firm: { name: 'Escritório' },
        ...invoicingProps({ invoices: [{ ...EMITTED_INVOICE, ...typed }] }),
    });
    assert.match(list.container.textContent, /Retenção federal digitada à mão: R\$\s465,00/);
    assert.doesNotMatch(list.container.textContent, /PIS\/COFINS\/CSLL não calculados/);
    await list.unmount();

    const client = { ...EMITTED_INVOICE, description: 'Honorários', autonomous: false, simples_nacional: false };
    const cases = [
        {
            fields: { irrf_cents: '15000', typed_withheld_kind: 'contribuicoes' },
            shown: /PIS, COFINS e CSLL foi digitado/,
            absent: /não está calculada/,
        },
        {
            fields: { irrf_cents: null, public_body_payer: true, typed_withheld_kind: 'orgao_publico' },
            shown: /no lugar do IRRF e da CSLL/,
            absent: /IRRF retido|CSLL retida/,
        },
        {
            // The lawyer opened a firm after this receipt.
            fields: { irrf_cents: null, autonomous: false, typed_withheld_kind: 'recibo' },
            shown: /IRPF e INSS foi digitado/,
            absent: /IRRF retido|órgão público/,
        },
    ];
    for (const { fields, shown, absent } of cases) {
        const view = await show(InvoiceClient, {
            invoice: { ...client, ...typed, total_minutes: 60, ...fields },
            items: [],
        });
        assert.match(view.container.textContent, shown);
        assert.match(view.container.textContent, /\(valor digitado\)− R\$\s465,00/);
        assert.doesNotMatch(view.container.textContent, absent);
        await view.unmount();
    }
});

const BOOK = {
    month: '2027-01',
    payer: 'Empresa',
    payer_id: 7,
    payer_document_masked: '••••0191',
    invoice_number: '2027/000001',
    irrf_cents: '15000',
    csll_cents: null,
    csrf_cents: '0',
    iss_cents: '0',
    typed_withheld_cents: '46500',
    total_cents: '61500',
};

await test('the books keep typed amounts in their own column', async () => {
    const typed = await show(WithholdingSection, { rows: [BOOK] });
    assert.match(typed.container.textContent, /Federais \(digitado\)/);
    assert.match(typed.container.textContent, /R\$\s465,00/);
    assert.match(typed.container.textContent, /digitados por uma pessoa/);
    assert.doesNotMatch(typed.container.textContent, /o cliente pode ter retido/);
    await typed.unmount();

    const empty = await show(WithholdingSection, { rows: [{ ...BOOK, typed_withheld_cents: null }] });
    assert.doesNotMatch(empty.container.textContent, /digitado/);
    assert.match(empty.container.textContent, /o cliente pode ter retido/);
    await empty.unmount();

    const totals = await show(WithholdingTotalsSection, { rows: [{ ...BOOK, not_calculated: 0, typed: 1 }] });
    assert.match(totals.container.textContent, /inclui valor digitado em 1 nota/);
    await totals.unmount();
});

await test('the NFS-e preview does not call the typed amount CSLL', async () => {
    const preview = {
        service_gross_cents: '1000000',
        expense_excluded_cents: '0',
        iss_cents: '0',
        irrf_cents: '15000',
        csll_cents: '0',
        csrf_cents: '0',
        net_cents: '938500',
        contributions_calculated: false,
        typed_withheld_cents: '46500',
    };
    const view = await show(PreviewAmounts, { preview });
    assert.match(view.container.textContent, /Tributos federais \(valor digitado\)/);
    assert.doesNotMatch(view.container.textContent, /CSLL/);
    assert.match(view.container.textContent, /IRRFR\$\s150,00/);
    await view.unmount();

    // The typed amount of a public body replaces the IRRF: its zero is not a calculated zero.
    const replaced = { ...preview, irrf_cents: '0', irrf_calculated: false, net_cents: '953500' };
    const body = await show(PreviewAmounts, { preview: replaced });
    assert.doesNotMatch(body.container.textContent, /IRRF/);
    await body.unmount();
});
