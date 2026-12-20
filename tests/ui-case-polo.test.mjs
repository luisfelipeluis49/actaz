// Client polo on cases (#198): case form, dossier summary, case list filter/badge and jurimetrics by polo.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { act, installDom, key, mount } from './support/dom.mjs';
import { setPage } from './support/inertia-stub.mjs';

installDom();
const React = await import('react');
const alias = { '@inertiajs/react': 'tests/support/inertia-stub.mjs' };
const { default: CaseForm } = await bundle('resources/js/pages/Erp/Law/Cases/Form.tsx', 'ui-polo-form', alias);
const { default: CaseIndex } = await bundle('resources/js/pages/Erp/Law/Cases/Index.tsx', 'ui-polo-index', alias);
const { default: CaseSummary } = await bundle(
    'resources/js/components/law/cases/CaseSummary.tsx',
    'ui-polo-summary',
    alias,
);
const { default: Jurimetria } = await bundle('resources/js/pages/Erp/Law/Jurimetria/Index.tsx', 'ui-polo-juri', alias);
const h = React.createElement;

const POLOS = ['ativo', 'passivo', 'terceiro'];
const FIRM = { id: 1, name: 'Escritório Teste' };
const AUTH = { user: { name: 'Ana Souza', email: 'ana@escritorio.test' }, permissions: ['jurimetria.ver'] };
const MEMBERS = [{ id: 7, name: 'Ana Souza' }];
const AREAS = [{ value: 'civil', label: 'Cível' }];

async function render(Component, props, url = '/erp/juridico/processos', errors = {}) {
    installDom();
    setPage({ url, props: { auth: AUTH, errors, ...props } });
    return mount(h(Component, props));
}

const options = (select) => [...select.querySelectorAll('option')].map((o) => [o.value, o.textContent]);
const calls = () => globalThis.__INERTIA_CALLS__;

function setValue(element, value) {
    Object.getOwnPropertyDescriptor(window.HTMLSelectElement.prototype, 'value').set.call(element, value);
    element.dispatchEvent(new window.Event('change', { bubbles: true }));
}

const caseView = (extra = {}) => ({
    id: 5,
    case_type: 'judicial',
    title: 'Ação de cobrança',
    status: 'active',
    case_number: null,
    court: 'TJSP',
    court_unit: null,
    district: null,
    state: null,
    instance: null,
    phase: null,
    practice_area: 'civil',
    client_polo: 'passivo',
    subject: null,
    opposing_party: null,
    cause_value: null,
    opened_on: null,
    closed_on: null,
    description: null,
    contact_id: null,
    responsible_user_id: null,
    is_sealed: false,
    ...extra,
});

const formProps = (legalCase) => ({
    firm: FIRM,
    legal_case: legalCase,
    clients: [{ id: 3, name: 'Cliente A' }],
    members: MEMBERS,
    practice_areas: AREAS,
    client_polos: POLOS,
    can_manage_sealed: false,
});

await test('case form: polo select lists the allowed polos with an empty "Não informado" option', async () => {
    await render(CaseForm, formProps(null), '/erp/juridico/processos/novo');
    const select = document.querySelector('select[name="client_polo"]');
    assert.ok(select, 'client_polo select is rendered');
    assert.equal(select.id, 'case-client_polo');
    assert.equal(document.querySelector('label[for="case-client_polo"]').textContent.trim(), 'Polo do cliente');
    assert.deepEqual(options(select), [
        ['', 'Não informado'],
        ['ativo', 'Polo ativo (autor / requerente)'],
        ['passivo', 'Polo passivo (réu / requerido)'],
        ['terceiro', 'Terceiro interessado'],
    ]);
    assert.equal(select.value, '');
});

await test('case form: editing keeps the stored polo selected', async () => {
    await render(CaseForm, formProps(caseView()), '/erp/juridico/cases/5/edit');
    assert.equal(document.querySelector('select[name="client_polo"]').value, 'passivo');
    assert.equal(document.querySelector('form').getAttribute('action'), '/erp/juridico/cases/5');
});

await test('case form: an invalid polo error is shown inline and linked to the field', async () => {
    globalThis.__INERTIA_FORM_ERRORS__ = { client_polo: 'Escolha um polo válido.' };
    try {
        await render(CaseForm, formProps(null), '/erp/juridico/processos/novo');
    } finally {
        delete globalThis.__INERTIA_FORM_ERRORS__;
    }
    const select = document.querySelector('select[name="client_polo"]');
    assert.equal(select.getAttribute('aria-invalid'), 'true');
    const described = (select.getAttribute('aria-describedby') ?? '').split(' ').filter(Boolean);
    const messages = described.map((id) => document.getElementById(id)?.textContent ?? '');
    assert.ok(
        messages.some((text) => text.includes('Escolha um polo válido.')),
        messages.join(' | '),
    );
    assert.match(document.querySelector('[role="alert"]').textContent, /Revise os campos destacados/);
});

await test('dossier summary: shows the polo label, or "Não informado" when absent', async () => {
    const summary = (polo) => ({
        ...caseView({ client_polo: polo }),
        cause_value_cents: null,
        outcome: null,
        outcome_at: null,
        outcome_amount: null,
        revision: 1,
    });
    installDom();
    await mount(h(CaseSummary, { legalCase: summary('ativo'), areaLabels: {}, responsibleName: null }));
    const detail = () =>
        [...document.querySelectorAll('dt')].find((dt) => dt.textContent === 'Polo do cliente')?.nextElementSibling;
    assert.equal(detail().textContent, 'Polo ativo (autor / requerente)');
    installDom();
    await mount(h(CaseSummary, { legalCase: summary(null), areaLabels: {}, responsibleName: null }));
    assert.equal(detail().textContent, 'Não informado');
});

const row = (id, polo, extra = {}) => ({
    id,
    title: `Caso ${id}`,
    case_type: 'judicial',
    case_number: null,
    subject: null,
    is_sealed: false,
    status: 'active',
    practice_area: 'civil',
    client_polo: polo,
    court: null,
    client_name: `Cliente ${id}`,
    responsible_name: null,
    updated_at: '2026-12-19T10:00:00Z',
    ...extra,
});

const indexProps = (filters = {}, rows = [row(1, 'ativo'), row(2, null)]) => ({
    firm: FIRM,
    cases: { data: rows, links: [], total: rows.length },
    filters: {
        q: '',
        status: null,
        case_type: null,
        practice_area: null,
        client_polo: null,
        responsible_user_id: null,
        ...filters,
    },
    members: MEMBERS,
    practice_areas: AREAS,
    client_polos: POLOS,
    can_manage: true,
});

await test('case list: polo filter reflects the query and submits client_polo', async () => {
    await render(CaseIndex, indexProps({ client_polo: 'passivo' }));
    const select = document.getElementById('client_polo');
    assert.ok(select, 'polo filter select');
    assert.equal(document.querySelector('label[for="client_polo"]').textContent.trim(), 'Polo do cliente');
    assert.equal(select.value, 'passivo');
    assert.deepEqual(
        options(select).map(([value]) => value),
        ['', ...POLOS],
    );
    await act(() => setValue(select, 'terceiro'));
    await act(() => document.querySelector('form[role="search"]').requestSubmit());
    const [method, url, query] = calls().at(-1);
    assert.equal(method, 'get');
    assert.equal(url, '/erp/juridico/processos');
    assert.deepEqual(query, { client_polo: 'terceiro' });
});

await test('case list: rows with a polo show a compact badge; rows without one show none', async () => {
    await render(CaseIndex, indexProps());
    const rows = [...document.querySelectorAll('tbody tr')];
    assert.equal(rows.length, 2);
    const clientCell = (tr) => tr.querySelectorAll('td')[1];
    assert.equal(clientCell(rows[0]).querySelector('[data-tone]')?.textContent, 'Polo ativo');
    assert.equal(clientCell(rows[1]).querySelector('[data-tone]')?.textContent ?? null, null);
});

await test('case list: the peek button opens a labelled panel, Escape closes it and restores focus', async () => {
    await render(CaseIndex, indexProps({}, [row(1, 'ativo', { is_sealed: true, court: 'TJSP' }), row(2, null)]));
    assert.equal(document.querySelector('aside[aria-labelledby="case-preview-title"]'), null);
    const peek = document.querySelector('[data-peek="1"]');
    await act(() => peek.click());
    const panel = document.querySelector('aside[aria-labelledby="case-preview-title"]');
    assert.ok(panel, 'preview panel');
    assert.equal(panel.querySelector('h2').textContent, 'Caso 1');
    assert.match(panel.textContent, /Segredo de justiça/);
    assert.equal(panel.querySelector('a').getAttribute('href'), '/erp/juridico/cases/1');
    assert.ok(panel.querySelector('button[aria-label="Fechar resumo"]'));
    await act(() => key(document.activeElement, 'Escape'));
    assert.equal(document.querySelector('aside[aria-labelledby="case-preview-title"]'), null);
    assert.equal(document.activeElement, peek);
});

const summary = (n) => ({
    n,
    merits: n,
    successes: Math.floor(n / 2),
    settlements: 1,
    success_bp: 5000,
    success_low_bp: 3000,
    success_high_bp: 7000,
    settlement_bp: 1000,
    average_days: 120,
});
const group = (key, label, n) => ({ key, label, ...summary(n) });
const DIMENSIONS = ['area', 'tribunal', 'fase', 'polo', 'responsavel', 'cliente', 'periodo'];

const juriProps = (extra = {}) => ({
    firm: { name: 'Escritório Teste' },
    filters: { de: '2026-01', ate: '2026-12', responsavel: null, polo: null, processo: null },
    members: MEMBERS,
    client_polos: POLOS,
    overview: {
        total: summary(20),
        distribution: [{ outcome: 'procedente', n: 10 }],
        dimensions: DIMENSIONS.map((key) => ({
            key,
            groups:
                key === 'polo'
                    ? [
                          group('ativo', 'Polo ativo', 12),
                          group('passivo', 'Polo passivo', 6),
                          group('~', 'Não informado', 5),
                      ]
                    : [],
        })),
    },
    open_cases: [
        { id: 11, title: 'Caso aberto A', practice_area: 'civil', court: 'TJSP', client_polo: 'ativo' },
        { id: 12, title: 'Caso aberto B', practice_area: 'civil', court: null, client_polo: null },
    ],
    estimate: null,
    ...extra,
});

const estimateOf = (basis) => ({
    case_id: 11,
    estimate: { basis, sample: 12, success_bp: 6000, low_bp: 4000, high_bp: 8000, settlement_bp: 1000, similar: 14 },
});

await test('jurimetria: polo filter defaults to "Todos os polos" and submits the polo query param', async () => {
    await render(Jurimetria, juriProps(), '/erp/juridico/jurimetria');
    const select = document.getElementById('juri-polo');
    assert.ok(select, 'polo filter');
    assert.equal(document.querySelector('label[for="juri-polo"]').textContent.trim(), 'Polo do cliente');
    assert.deepEqual(options(select)[0], ['', 'Todos os polos']);
    assert.equal(select.value, '');
    await act(() => setValue(select, 'passivo'));
    await act(() => select.closest('form').requestSubmit());
    const [method, url, data] = calls().at(-1);
    assert.equal(method, 'get');
    assert.equal(url, '/erp/juridico/jurimetria');
    assert.equal(data.polo, 'passivo');
    assert.equal(data.de, '2026-01');
});

await test('jurimetria: the stored polo filter is selected and a server error is shown inline', async () => {
    const props = juriProps({
        filters: { de: '2026-01', ate: '2026-12', responsavel: null, polo: 'terceiro', processo: null },
    });
    await render(Jurimetria, props, '/erp/juridico/jurimetria', { polo: 'Selecione um polo válido.' });
    const select = document.getElementById('juri-polo');
    assert.equal(select.value, 'terceiro');
    assert.equal(select.getAttribute('aria-invalid'), 'true');
    assert.match(document.body.textContent, /Selecione um polo válido\./);
});

await test('jurimetria: renders all seven dimension tables, including "Por polo do cliente"', async () => {
    await render(Jurimetria, juriProps(), '/erp/juridico/jurimetria');
    const captions = [...document.querySelectorAll('table caption')].map((c) => c.textContent);
    assert.equal(captions.length, 7);
    assert.ok(captions.includes('Por polo do cliente'));
    const table = document.getElementById('juri-polo-heading') ?? document.querySelector('#juri-polo');
    void table;
    const poloSection = [...document.querySelectorAll('section')].find(
        (section) => section.querySelector('h2')?.textContent === 'Por polo do cliente',
    );
    const labels = [...poloSection.querySelectorAll('tbody th[scope="row"]')].map((th) => th.textContent);
    assert.deepEqual(labels, ['Polo ativo', 'Polo passivo', 'Não informado']);
});

await test('jurimetria: estimate picker shows the open case polo and polo-aware basis copy', async () => {
    await render(Jurimetria, juriProps({ estimate: estimateOf('area_court_polo') }), '/erp/juridico/jurimetria');
    const picker = document.getElementById('juri-processo');
    assert.deepEqual(options(picker).slice(1), [
        ['11', 'Caso aberto A · Polo ativo'],
        ['12', 'Caso aberto B'],
    ]);
    assert.match(document.body.textContent, /Base: mesma área, tribunal e polo do cliente\./);
    await render(Jurimetria, juriProps({ estimate: estimateOf('area_polo') }), '/erp/juridico/jurimetria');
    assert.match(document.body.textContent, /Base: mesma área e polo do cliente/);
    await render(Jurimetria, juriProps({ estimate: estimateOf('area') }), '/erp/juridico/jurimetria');
    assert.match(document.body.textContent, /Base: mesma área de atuação \(/);
});
