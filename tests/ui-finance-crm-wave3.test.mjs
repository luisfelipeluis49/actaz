// Wave 3 of #395: the confirmations that replaced window.confirm, the budget year and one page title.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { act, installDom, mount } from './support/dom.mjs';
import { setPage } from './support/inertia-stub.mjs';
import { PREVIEW } from './support/nfse-preview.mjs';

installDom();
const React = await import('react');
const h = React.createElement;
const alias = { '@inertiajs/react': 'tests/support/inertia-stub.mjs' };
const Invoicing = () => headerPages.find(([path]) => path === 'Finance/Invoicing')[1];
const load = async (path, name) =>
    (await bundle(`resources/js/pages/Erp/${path}.tsx`, `ui-wave3-${name}`, alias)).default;

const Charges = await load('Finance/Charges', 'charges');
const ClientFunds = await load('Finance/ClientFunds', 'client-funds');
const Statement = await load('Finance/ClientFundStatement', 'statement');
const Budget = await load('Finance/Budget', 'budget');
function fundsProps(kind) {
    return {
        receipts: [],
        balances: [],
        statements: [],
        authorizations: [],
        retention_agreements: [],
        fee_titles: [],
        clients: [],
        cases: [],
        accounts: [{ id: 3, name: 'Conta', kind, active: true }],
        expenses: [],
        bank_details: [],
        can_manage: true,
    };
}

const HEADERS = [
    ['Finance/Books', { from: '2026-01', until: '2026-02', legal_note: 'Nota', report: emptyReport() }],
    [
        'Finance/Book',
        {
            filters: { from: '2026-01', until: '2026-02' },
            rows: [],
            recognition: 'caixa',
            receipts_total: '0',
            payments_total: '0',
        },
    ],
    ['Finance/Export', { from: '2026-01', until: '2026-02', formats: ['ledger'], zip_available: false }],
    ['Finance/Indices', { indices: [], can_manage: true, bacen_notice: '' }],
    ['Finance/Retention', { tax_proceeding: [false, null], clients: [], can_manage: true, purge_note: '' }],
    ['Finance/Sucumbencia', { rows: [], events: [] }],
    ['Finance/SucumbenciaSplits', { members: [], agreements: [] }],
    ['Finance/WebhookToken', { token: 'abc', webhook_url: 'https://actaz.test/hook' }],
    ['Timesheets/BillingConfig', { legal_case: { id: 4, title: 'Caso' }, config: null, bands: [], overrides: [] }],
    ['Crm/ChecklistTemplates', { templates: [] }],
    ['Crm/ConflictRecords', { records: [] }],
    ['Finance/ClientFunds', fundsProps('banco')],
    ['Finance/Invoicing', invoicingProps()],
    ['Relatorios/Index', reportProps()],
    ['Crm/Reports', { filters: { de: '2026-01', ate: '2026-02' }, report: crmReport() }],
];
const headerPages = [];
for (const [path, props] of HEADERS) {
    headerPages.push([path, await load(path, path.replace('/', '-').toLowerCase()), props]);
}

function invoicingProps(overrides = {}) {
    const lists = ['queue', 'expense_queue', 'restricted', 'restricted_expenses', 'invoices', 'categories'];
    return {
        ...Object.fromEntries(lists.map((name) => [name, []])),
        drafts: {},
        can_manage: true,
        can_add_manual: true,
        is_admin: true,
        month: '2026-12-01',
        today: '2026-12-22',
        legal_form: 'sociedade',
        tax_regime: 'lucro_presumido',
        iss_retention_bps: 0,
        iss_fixo: false,
        filters: { status: null, client_id: null, month: null },
        nfse_settings: {
            firm_id: 1,
            enabled: false,
            environment: 'homologacao',
            production_confirmed_at: null,
            cnpj: null,
            municipal_registration: null,
            municipality_ibge: null,
            municipality_convenio: 'desconhecido',
            formerly_simples_migrated: false,
            op_simp_nac: null,
            reg_ap_trib_sn: null,
            reg_esp_trib: '0',
            national_service_code: null,
            municipal_service_code: null,
            nbs_code: null,
            ibscbs_c_ind_op: null,
            ibscbs_cst: null,
            ibscbs_c_class_trib: null,
            iss_rate_bps: null,
            dps_series: null,
            next_dps_number: 1,
            revision: 0,
        },
        nfse_route: {
            kind: 'unsupported',
            reason: 'Informe o código IBGE e o regime tributário nas configurações de NFS-e.',
        },
        nfse_cert_custody_enabled: false,
        firm_certificates: [],
        nfse_documents: {},
        ...overrides,
    };
}

function reportProps() {
    return {
        tabs: ['kpis'],
        tab: 'kpis',
        filters: { de: '2026-01', ate: '2026-02', responsavel: null },
        members: [],
        report: { metrics: [], columns: [{ label: 'Membro', format: 'text' }], rows: [] },
    };
}

function emptyReport() {
    const lists = ['cash_book', 'cash_basis', 'accrual_basis', 'withholding', 'withholding_totals'];
    return {
        ...Object.fromEntries([...lists, 'third_party_subledger'].map((name) => [name, []])),
        autonomo: [],
        autonomo_year_summary: [],
        legal_form: 'sociedade',
        recognition: 'caixa',
        personal_expenses_cents: '0',
    };
}

function crmReport() {
    const lists = ['by_month', 'by_area', 'by_loss_reason', 'by_lawyer', 'by_channel'];
    const totals = { created: 0, won: 0, lost: 0, open: 0, conversion_bp: null };
    return { totals, ...Object.fromEntries(lists.map((name) => [name, []])) };
}

const firm = { id: 1, name: 'Souza Advogados' };
const calls = () => globalThis.__INERTIA_CALLS__;

async function render(Page, props) {
    installDom();
    setPage({ url: '/erp', props: { auth: { user: { id: 1, name: 'Ana' }, permissions: ['finance.manage'] } } });
    globalThis.__INERTIA_ERRORS__ = undefined;
    globalThis.__INERTIA_FORM_ERRORS__ = undefined;
    return mount(h(Page, { firm, ...props }));
}

const button = (text, root = document) =>
    [...root.querySelectorAll('button')].find((element) => element.textContent.trim() === text);
const inDialog = (text) => act(() => button(text, document.querySelector('dialog[open]')).click());
const asking = () => Boolean(document.querySelector('dialog[open]'));
const send = (form) =>
    act(() => {
        form.dispatchEvent(new window.Event('submit', { bubbles: true, cancelable: true }));
    });

async function change(element, value) {
    await act(() => {
        Reflect.set(Object.getPrototypeOf(element), 'value', value, element);
        element.dispatchEvent(new window.Event('input', { bubbles: true }));
        element.dispatchEvent(new window.Event('change', { bubbles: true }));
    });
}

await test('every migrated page has exactly one title', async () => {
    for (const [path, Page, props] of headerPages) {
        const view = await render(Page, props);
        assert.equal(view.container.querySelectorAll('h1').length, 1, path);
        await view.unmount();
    }
});

const CONNECTION = {
    id: 9,
    provider: 'asaas',
    environment: 'producao',
    status: 'active',
    account_id: null,
    configured_at: '2026-01-02',
    boleto_liberado: true,
    boleto_confirmed_on: null,
};

await test('disconnecting the provider asks first and is sent once', async () => {
    const view = await render(Charges, {
        administrator: true,
        connection: CONNECTION,
        webhook_url: null,
        accounts: [],
        titles: [],
        selected_title_id: null,
        charges: [],
        inbox_errors: [],
    });
    const disconnect = () => act(() => button('Desconectar', view.container).click());
    await disconnect();
    await inDialog('Cancelar');
    assert.equal(calls().length, 0);

    await disconnect();
    await disconnect();
    await inDialog('Desconectar');
    await disconnect();
    assert.deepEqual(calls(), [['post', '/erp/financeiro/cobrancas/conexao/9/desconexao']]);
    assert.equal(view.container.querySelectorAll('h1').length, 1);
});

const RECEIPTS = '/erp/financeiro/valores-de-terceiros/recebimentos';
const STATEMENTS = '/erp/financeiro/valores-de-terceiros/prestacoes';

async function fundsForm(kind, heading) {
    const view = await render(ClientFunds, fundsProps(kind));
    const section = view.container.querySelector(`section[aria-labelledby="${heading}"]`);
    const account = [...section.querySelectorAll('select')].find((select) => select.querySelector('option[value="3"]'));
    await change(account, '3');
    return section.querySelector('form');
}

for (const [name, heading, url, confirmLabel] of [
    ['receipt', 'receipt-heading', RECEIPTS, 'Registrar como valor de terceiros'],
    ['statement', 'statement-heading', STATEMENTS, 'Gerar prestação e registrar repasse'],
]) {
    await test(`a ${name} on a bank account waits for the confirmation`, async () => {
        const form = await fundsForm('banco', heading);
        await send(form);
        await inDialog('Cancelar');
        assert.equal(calls().length, 0);

        await send(form);
        await inDialog(confirmLabel);
        await send(form);
        assert.deepEqual(
            calls().map(([method, to]) => [method, to]),
            [['post', url]],
        );
    });

    await test(`a ${name} on the third-party account is sent without a question`, async () => {
        const form = await fundsForm('transitoria_terceiros', heading);
        await send(form);
        assert.equal(asking(), false);
        assert.equal(calls().length, 1);
        assert.equal(calls()[0][1], url);
    });
}

await test('reversing a statement asks first and sends the date and the reason', async () => {
    const statement = {
        id: 5,
        year: 2026,
        number: 1,
        client_name: 'Cliente',
        gross_cents: '100',
        fees_cents: '0',
        expenses_cents: '0',
        tax_cents: '0',
        net_cents: '100',
        transferred_on: '2026-01-02',
        proof_reference: 'x',
        tax_description: null,
        reversed: false,
    };
    const view = await render(Statement, { statement, items: [], expenses: [], can_manage: true });
    await change(view.container.querySelector('input[name="reversed_on"]'), '2026-01-03');
    await change(view.container.querySelector('textarea[name="reason"]'), 'Erro de conta');
    const form = view.container.querySelector('textarea[name="reason"]').closest('form');
    await send(form);
    await inDialog('Cancelar');
    assert.equal(calls().length, 0);

    await send(form);
    await inDialog('Estornar prestação de contas');
    await send(form);
    assert.deepEqual(calls(), [
        ['post', `${STATEMENTS}/5/estornar`, { reversed_on: '2026-01-03', reason: 'Erro de conta' }],
    ]);
    assert.equal(view.container.querySelectorAll('h1').length, 1);
});

const budgetProps = (year, cents) => ({
    firm,
    year,
    lines: [
        {
            category_id: 1,
            category_name: 'Aluguel',
            month: 1,
            planned_cents: cents,
            actual_cents: '0',
            variance_cents: '0',
            variance_bps: null,
        },
    ],
    budgets: [],
    categories: [{ id: 1, name: 'Aluguel', nature: 'despesa', active: true, code: 'aluguel' }],
    can_manage: true,
    recognition: 'caixa',
    legal_form: 'sociedade',
    personal_expenses: '0',
});

await test('opening another budget year shows that year in the grid', async () => {
    const view = await render(Budget, budgetProps(2026, '12300'));
    const first = () => view.container.querySelector('table input').value;
    const before = first();
    await view.rerender(h(Budget, budgetProps(2027, '45600')));
    assert.notEqual(first(), before);
    assert.match(first(), /456/);
    assert.equal(view.container.querySelectorAll('h1').length, 1);
});

const clicks = (element) =>
    act(() => {
        element.click();
        element.click();
    });

await test('revoking an authorization and deleting bank details are sent once', async () => {
    const authorization = {
        id: 8,
        client_name: 'Cliente',
        kind: 'clausula_contratual',
        document_reference: 'x',
        clause: 'c',
        signed_on: null,
        revoked: false,
    };
    const view = await render(ClientFunds, {
        ...fundsProps('banco'),
        authorizations: [authorization],
        clients: [{ id: 2, name: 'Cliente' }],
        bank_details: [[2, 'PIX']],
    });
    await clicks(button('Revogar', view.container));
    assert.equal(calls().length, 1);
    const bank = view.container.querySelector('section[aria-labelledby="bank-heading"]');
    await change(bank.querySelector('select'), '2');
    await clicks([...bank.querySelectorAll('button')].at(-1));
    assert.deepEqual(calls().slice(1), [['delete', '/erp/financeiro/valores-de-terceiros/clientes/2/dados-bancarios']]);
});

await test('invoice filters apply at once, and the client number only on Enter', async () => {
    const view = await render(Invoicing(), invoicingProps());
    const bar = view.container.querySelector('form[role="search"]');
    await change(bar.querySelector('input[name="client_id"]'), 'n 12');
    assert.equal(bar.querySelector('input[name="client_id"]').value, '12');
    assert.equal(calls().length, 0);
    await send(bar);
    await change(bar.querySelector('input[name="month"]'), '2026-11');
    assert.deepEqual(calls(), [
        ['get', '/erp/financeiro/faturamento', { client_id: '12' }],
        ['get', '/erp/financeiro/faturamento', { client_id: '12', month: '2026-11' }],
    ]);
});

await test('the invoice filters have a submit button, so Enter applies the client where months are text', async () => {
    const view = await render(Invoicing(), invoicingProps());
    const bar = view.container.querySelector('form[role="search"]');
    const submit = bar.querySelector('button[type="submit"]');
    assert.equal(Boolean(submit), true);
    await change(bar.querySelector('input[name="client_id"]'), '12');
    await act(() => submit.click());
    assert.deepEqual(calls(), [['get', '/erp/financeiro/faturamento', { client_id: '12' }]]);
});

const EMITTED_INVOICE = {
    id: 42,
    invoice_number: '2026-0042',
    client_contact_id: 7,
    client_name: 'Cliente Modelo',
    client_is_company: true,
    competence_month: '2026-12-01',
    status: 'emitida',
    public_body_payer: false,
    issued_on: '2026-12-22',
    due_on: '2026-12-30',
    gross_cents: '100000',
    expense_cents: '0',
    irrf_cents: '0',
    csrf_cents: '0',
    iss_cents: '0',
    net_cents: '100000',
    nsfe_number: null,
    nsfe_issued_on: null,
    nsfe_has_xml: false,
    receivable_title_id: 10,
    expense_receivable_title_id: null,
    receivable_status: 'aberto',
    expense_receivable_status: null,
};

await test('invoicing page shows NFS-e preview button only when NFS-e is enabled', async () => {
    const base = invoicingProps({ invoices: [EMITTED_INVOICE] });
    const offView = await render(Invoicing(), base);
    assert.equal(button('Prévia e emissão de NFS-e', offView.container), undefined);
    assert.match(offView.container.textContent, /Desativada/);
    await offView.unmount();

    const onView = await render(
        Invoicing(),
        invoicingProps({
            invoices: [EMITTED_INVOICE],
            nfse_settings: { ...base.nfse_settings, enabled: true },
        }),
    );
    assert.ok(button('Prévia e emissão de NFS-e', onView.container));
    assert.match(onView.container.textContent, /Ativa · Homologação/);
    await onView.unmount();
});

function nfsePage(document = {}) {
    const base = invoicingProps();
    const nfse_documents = document.status
        ? { 42: { id: 1, invoice_id: 42, environment: 'homologacao', is_stale: false, ...document } }
        : {};
    return invoicingProps({
        invoices: [EMITTED_INVOICE],
        nfse_settings: { ...base.nfse_settings, enabled: true },
        nfse_documents,
    });
}

await test('an abandoned NFS-e attempt has a way forward and a live one can be reloaded', async () => {
    const realFetch = globalThis.fetch;
    for (const status of ['preparada', 'enviando']) {
        const view = await render(Invoicing(), nfsePage({ status }));
        assert.match(view.container.textContent, /Envio em andamento\./);
        assert.equal(button('Prévia e emissão de NFS-e', view.container), undefined);
        await act(() => button('Atualizar', view.container).click());
        assert.deepEqual(calls(), [['reload']]);
        await view.unmount();
    }

    const prepared = await render(Invoicing(), nfsePage({ status: 'preparada', is_stale: true }));
    assert.match(prepared.container.textContent, /nada foi transmitido\. Abra a prévia para continuar/);
    globalThis.fetch = async () => ({ ok: true, json: async () => ({ ...PREVIEW, is_same_id_resend: true }) });
    await act(() => button('Prévia e emissão de NFS-e', prepared.container).click());
    assert.match(document.querySelector('dialog[open]').textContent, /nada foi transmitido, e será usado o mesmo/);
    assert.ok(button('Confirmar e emitir NFS-e', document.querySelector('dialog[open]')));
    await prepared.unmount();

    const sending = await render(Invoicing(), nfsePage({ status: 'enviando', is_stale: true }));
    assert.match(sending.container.textContent, /Resultado desconhecido/);
    await act(() => button('Consultar resultado na autoridade fiscal', sending.container).click());
    assert.deepEqual(calls(), [['post', '/erp/financeiro/faturamento/42/nfse/consulta']]);
    await sending.unmount();
    globalThis.fetch = realFetch;
});

await test('NFS-e preview opens in a dialog that stays put while sending and after a refusal', async () => {
    let loads = 0;
    const realFetch = globalThis.fetch;
    globalThis.fetch = async () => {
        loads += 1;
        return { ok: true, json: async () => PREVIEW };
    };
    const view = await render(Invoicing(), nfsePage());
    await act(() => button('Prévia e emissão de NFS-e', view.container).click());
    const dialog = document.querySelector('dialog[open]');
    assert.match(dialog.textContent, /R\$\s985,00/);
    assert.match(dialog.textContent, /19\.131\.243\/0001-97/);

    const confirm = dialog.querySelector('footer button:last-child');
    await act(() => confirm.click());
    await act(() => confirm.click());
    assert.deepEqual(calls(), [['post', '/erp/financeiro/faturamento/42/nfse/emissao']]);
    await act(() => dialog.querySelector('[aria-label="Fechar"]').click());
    await act(() => dialog.click());
    await act(() => dialog.dispatchEvent(new window.Event('cancel', { cancelable: true })));
    const escape = new window.KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true });
    document.body.dispatchEvent(escape);
    assert.equal(escape.defaultPrevented, true);
    assert.equal(asking(), true);

    const options = globalThis.__INERTIA_POST_OPTIONS__;
    await act(() => {
        options.onError({ preview: 'As configurações mudaram.' });
        options.onFinish();
    });
    assert.match(dialog.textContent, /As configurações mudaram\./);
    assert.equal(loads, 2);
    await inDialog('Fechar prévia');
    assert.equal(asking(), false);
    globalThis.fetch = realFetch;
    await view.unmount();
});
