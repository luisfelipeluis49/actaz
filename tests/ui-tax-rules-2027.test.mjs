// Withheld taxes and the one ISS rate on the invoicing pages (#473).
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { act, installDom, mount } from './support/dom.mjs';
import { setPage } from './support/inertia-stub.mjs';
import { EMITTED_INVOICE, invoicingProps } from './support/invoicing-props.mjs';
import { PREVIEW } from './support/nfse-preview.mjs';
import { taxSettingsProps } from './support/tax-settings-props.mjs';

installDom();
const React = await import('react');
const alias = { '@inertiajs/react': 'tests/support/inertia-stub.mjs' };
const load = async (path) =>
    (await bundle(`resources/js/pages/Erp/${path}.tsx`, `ui-473-${path.replaceAll('/', '-')}`, alias)).default;
const Invoicing = await load('Finance/Invoicing');
const InvoiceClient = await load('Finance/InvoiceClient');
const Settings = await load('Adm/Impostos/Config');

const calls = () => globalThis.__INERTIA_CALLS__;

async function show(Page, props, errors) {
    installDom();
    setPage({ url: '/erp', props: { auth: { user: { id: 1, name: 'Ana' }, permissions: ['finance.manage'] } } });
    globalThis.__INERTIA_ERRORS__ = undefined;
    globalThis.__INERTIA_FORM_ERRORS__ = errors;
    return mount(React.createElement(Page, props));
}

const DRAFT = { ...EMITTED_INVOICE, status: 'rascunho', invoice_number: null, issued_on: null, due_on: null };
const CALCULATED = {
    gross_cents: '1000000',
    irrf_cents: '15000',
    csll_cents: '10000',
    iss_cents: '46737',
    net_cents: '928263',
    missing_answer: null,
    contributions_from: null,
};

const invoicing = (extra, errors) =>
    show(Invoicing, { firm: { name: 'Escritório' }, ...invoicingProps(extra) }, errors);

const draft = (preview, errors) =>
    invoicing(
        { invoices: [DRAFT], drafts: { 42: [] }, withholding_previews: { 42: { ...CALCULATED, ...preview } } },
        errors,
    );

const box = (view) => view.container.querySelector('[aria-label^="Prévia das retenções"]').textContent;

await test('a refusal about the certificate shows at the top of the invoicing page', async () => {
    const errors = {
        certificate: 'O certificado e-CNPJ A1 do escritório expirou.',
        cert_custody: 'Custódia desligada.',
    };
    installDom();
    const user = { id: 1, name: 'Ana' };
    setPage({ url: '/erp', props: { errors, auth: { user, permissions: ['finance.manage'] } } });
    const props = { firm: { name: 'Escritório' }, ...invoicingProps() };
    const view = await mount(React.createElement(Invoicing, props));
    const said = view.container.querySelector('[role="alert"]').textContent;
    for (const message of Object.values(errors)) assert.ok(said.includes(message), said);
    await view.unmount();
});

await test('a draft shows the CSLL alone, and says when it is not calculated yet', async () => {
    const now = await draft({});
    assert.match(box(now), /CSLLR\$\s100,00/);
    assert.match(box(now), /R\$\s9\.282,63/);
    assert.doesNotMatch(box(now), /PIS/);
    await now.unmount();

    const before = await draft({ csll_cents: null, contributions_from: '2027-05-01' });
    assert.match(box(before), /CSLLNão calculada/);
    assert.match(box(before), /emitidas a partir de 01\/05\/2027/);
    await before.unmount();
});

await test('a missing answer replaces the amounts and is repeated when the server refuses', async () => {
    const missing = 'Informe a alíquota de ISS da prefeitura.';
    const empty = { irrf_cents: null, csll_cents: null, iss_cents: null, net_cents: null };
    const view = await draft({ ...empty, missing_answer: missing }, { iss_settings: missing });
    assert.match(box(view), /Informe a alíquota de ISS/);
    assert.doesNotMatch(box(view), /IRRF|Não calculada/);
    assert.equal(view.container.querySelector('form [role="alert"]').textContent, missing);
    await view.unmount();
});

const issForm = (view) => view.container.querySelector('[aria-labelledby="iss-settings-title"]');
/** The ISS part of the page with the tax settings. */
const issSettings = (answers, { rate_options = [], is_admin = true } = {}) => {
    const settings = { iss_rate_bps: null, iss_withheld: true, iss_fixo: false, ...answers };
    return show(Settings, taxSettingsProps({ iss: { settings, rate_options }, is_admin }));
};

await test('two old rates stay in sight and none is chosen for the firm', async () => {
    const view = await issSettings({}, { rate_options: [500, 200] });
    assert.match(issForm(view).textContent, /mais de um lugar e guardou: 5,00%, 2,00%\./);
    assert.equal(issForm(view).querySelector('input[type="number"]').value, '');
    await view.unmount();

    const high = await issSettings({}, { rate_options: [600] });
    assert.match(issForm(high).textContent, /era 6,00%, e o máximo de ISS é 5%/);
    await high.unmount();
});

await test('the rate is sent with both answers, and only an administrator may type it', async () => {
    const view = await issSettings({ iss_rate_bps: 279 });
    await act(() => {
        const event = new window.Event('submit', { bubbles: true, cancelable: true });
        issForm(view).querySelector('form').dispatchEvent(event);
    });
    const [method, url, data] = calls().at(-1);
    assert.deepEqual([method, url], ['patch', '/erp/financeiro/faturamento/configuracoes']);
    assert.deepEqual(data, { iss_rate_percent: '2.79', iss_withheld: true, iss_fixo: false });
    await view.unmount();

    const member = await issSettings({ iss_rate_bps: 279 }, { is_admin: false });
    assert.equal(issForm(member).querySelector('input[type="number"]').disabled, true);
    const checkboxes = issForm(member).querySelectorAll('input[type="checkbox"]');
    assert.equal(checkboxes[0].disabled, true);
    assert.equal(checkboxes[1].disabled, false);
    assert.match(issForm(member).textContent, /Só um administrador/);
    await member.unmount();
});

await test('invoicing list marks uncalculated contributions under net and draft preview warns on public body', async () => {
    const view = await invoicing({
        invoices: [{ ...EMITTED_INVOICE, csll_cents: null }],
    });
    assert.match(view.container.textContent, /PIS\/COFINS\/CSLL não calculados/);
    await view.unmount();

    const pub = await draft({ public_body_payer: true });
    assert.match(box(pub), /órgão público pagador \(IN RFB 2\.356\/2026\)/);
    assert.doesNotMatch(pub.container.textContent, /Salvar regime do cliente/);
    await pub.unmount();

    const early = await draft({ public_body_payer: true, csll_cents: null, contributions_from: '2027-03-01' });
    assert.match(box(early), /órgão público pagador \(IN RFB 2\.356\/2026\)/);
    await early.unmount();

    const simplesErr = await draft(
        { public_body_payer: false },
        { is_simples_nacional: 'O regime Simples Nacional se aplica apenas a clientes pessoa jurídica.' },
    );
    assert.match(simplesErr.container.textContent, /Salvar regime do cliente/);
    assert.match(simplesErr.container.textContent, /apenas a clientes pessoa jurídica/);
    await simplesErr.unmount();

    const queueView = await invoicing({});
    const selects = queueView.container.querySelectorAll('section[aria-labelledby="queue-title"] select');
    assert.equal(selects.length, 2);
    await act(() => {
        selects[0].value = 'false';
        selects[0].dispatchEvent(new window.Event('change', { bubbles: true }));
    });
    assert.equal(queueView.container.querySelectorAll('section[aria-labelledby="queue-title"] select').length, 1);
    await queueView.unmount();
});

const CLIENT = {
    ...EMITTED_INVOICE,
    number: '2027/000001',
    description: 'Honorários',
    autonomous: false,
    simples_nacional: false,
    total_minutes: 60,
};

await test('the client reads the CSLL, the old amount, or that nothing was calculated', async () => {
    const cases = [
        { fields: { csll_cents: '1000' }, shown: /CSLL retida \(1%\)/, absent: /não está calculada|4,65%/ },
        {
            fields: { csll_cents: '0', csrf_cents: '4650' },
            shown: /PIS, COFINS e CSLL retidos \(4,65%\)/,
            absent: /não está calculada|\(1%\)/,
        },
        { fields: { csll_cents: null }, shown: /não está calculada nesta fatura/, absent: /\(1%\)|4,65%/ },
        {
            fields: { csll_cents: '0', csrf_cents: '0', legacy_tax_rules: true, payer_notice: 'IN RFB nº 1.234/2012' },
            shown: /IN RFB nº 1\.234\/2012/,
            absent: /CSLL retida|IN RFB 2\.356\/2026/,
        },
    ];
    for (const { fields, shown, absent } of cases) {
        const view = await show(InvoiceClient, { invoice: { ...CLIENT, ...fields }, items: [] });
        assert.match(view.container.textContent, shown);
        assert.doesNotMatch(view.container.textContent, absent);
        await view.unmount();
    }
});

await test('the note preview does not show zero for a CSLL that was never calculated and notes rounding shortfall', async () => {
    const fields = 'resources/js/components/finance/part-b/NfsePreviewFields.tsx';
    const { PreviewAmounts, PreviewFeeSplit } = await bundle(fields, 'ui-473-preview', alias);
    for (const [calculated, shown] of [
        [true, /CSLLR\$\s0,00/],
        [false, /CSLLNão calculada/],
    ]) {
        const view = await show(PreviewAmounts, { preview: { ...PREVIEW, contributions_calculated: calculated } });
        assert.match(view.container.textContent, shown);
        await view.unmount();
    }
    const splitView = await show(PreviewFeeSplit, {
        split: {
            service_cents: '11225895',
            cbs_cents: '1109118',
            ibs_cents: '10664',
            total_cents: '12345677',
            shortfall_cents: '1',
        },
        invoiceNet: '11475741',
    });
    assert.match(splitView.container.textContent, /diferença de arredondamento/i);
    assert.match(splitView.container.textContent, /0,01/);
    assert.match(splitView.container.textContent, /114\.757,41/);
    await splitView.unmount();
});

await test('the page says from which day a client in Simples withholds nothing', async () => {
    const invoices = [{ ...DRAFT, client_is_company: true }];
    const view = await invoicing({
        invoices,
        drafts: { 42: [] },
        withholding_previews: { 42: CALCULATED },
        nfse_rules_start: '2027-05-01',
    });
    const said = view.container.textContent;
    assert.match(said, /emitidas a partir de 01\/05\/2027, empresas do Simples Nacional não retêm IRRF nem CSLL/);
    assert.match(said, /Em notas anteriores, o ActaZ ainda calcula o IRRF/);
    await view.unmount();
});
