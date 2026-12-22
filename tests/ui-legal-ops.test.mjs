// Wave 1 of #395: confirmations, the optional rejection reason, filters in the address and one page title.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { act, installDom, mount } from './support/dom.mjs';
import { setPage } from './support/inertia-stub.mjs';

installDom();
const React = await import('react');
const h = React.createElement;
const alias = { '@inertiajs/react': 'tests/support/inertia-stub.mjs' };
const load = async (path, name) => (await bundle(path, `ui-legal-ops-${name}`, alias)).default;

const Hearings = await load('resources/js/pages/Erp/Law/Hearings/Index.tsx', 'hearings');
const Rules = await load('resources/js/pages/Erp/Law/Stagnation/Rules.tsx', 'rules');
const Suggestions = await load('resources/js/pages/Erp/Law/Calendar/Suggestions.tsx', 'suggestions');
const Vencimentos = await load('resources/js/pages/Erp/Law/Vencimentos/Index.tsx', 'vencimentos');
const Calendar = await load('resources/js/pages/Erp/Law/Calendar/Index.tsx', 'calendar');
const Fees = await load('resources/js/pages/Erp/Law/Cases/Fees.tsx', 'fees');

const firm = { id: 1, name: 'Souza Advogados' };
const calls = () => globalThis.__INERTIA_CALLS__;

async function render(Page, props) {
    installDom();
    setPage({ url: '/erp', props: { auth: { user: { id: 1, name: 'Ana' }, permissions: [] } } });
    globalThis.__INERTIA_ERRORS__ = undefined;
    globalThis.__INERTIA_FORM_ERRORS__ = undefined;
    return mount(h(Page, { firm, ...props }));
}

const button = (text, root = document) =>
    [...root.querySelectorAll('button')].find((element) => element.textContent.trim().startsWith(text));

async function change(element, value) {
    await act(() => {
        Reflect.set(Object.getPrototypeOf(element), 'value', value, element);
        element.dispatchEvent(new window.Event('input', { bubbles: true }));
        element.dispatchEvent(new window.Event('change', { bubbles: true }));
    });
}

await test('removing a stagnation rule waits for the confirmation', async () => {
    const view = await render(Rules, {
        rules: [{ id: 7, practice_area: null, label: 'Padrão do escritório', days: 60 }],
        practice_areas: [],
    });
    const remove = () => act(() => button('Excluir', view.container).click());
    const inDialog = (text) => act(() => button(text, document.querySelector('dialog[open]')).click());

    await remove();
    await inDialog('Cancelar');
    assert.equal(calls().length, 0);

    await remove();
    await inDialog('Excluir');
    assert.deepEqual(calls(), [['delete', '/erp/juridico/processos-parados/regras/7']]);
});

const SUGGESTION = {
    id: 3,
    title: 'Ponto facultativo',
    starts_on: '2026-12-24',
    ends_on: '2026-12-24',
    entry_type: 'holiday',
    applies_to: 'all',
    scope_label: 'TJSP',
    legal_basis: 'Provimento 1/2026',
    source_url: null,
    import_source: 'tjsp_json',
};

await test('a suggestion is rejected from a dialog; the reason is optional', async () => {
    const view = await render(Suggestions, { suggestions: [SUGGESTION], can_manage: true });
    await act(() => button('Rejeitar', view.container).click());
    assert.equal(calls().length, 0);
    await act(() => button('Rejeitar sugestão').click());
    assert.deepEqual(calls(), [['post', '/erp/juridico/calendario/sugestoes/3/rejeicao']]);
    assert.deepEqual(globalThis.__INERTIA_DATA__, { reason: null });
    assert.equal(view.container.querySelectorAll('h1').length, 1);

    const filled = await render(Suggestions, { suggestions: [SUGGESTION], can_manage: true });
    await act(() => button('Rejeitar', filled.container).click());
    await change(document.querySelector('dialog[open] textarea'), 'Ato revogado');
    await act(() => button('Rejeitar sugestão').click());
    assert.deepEqual(globalThis.__INERTIA_DATA__, { reason: 'Ato revogado' });
});

await test('vencimentos filters apply on change and the CSV follows them, status included', async () => {
    const view = await render(Vencimentos, {
        rows: [],
        total: 0,
        truncated: false,
        filters: { kind: null, responsible: null, case: null, status: null },
        kinds: [{ value: 'contrato', label: 'Contrato' }],
        members: [],
        cases: [],
        can_manage: false,
        today: '2026-12-22',
    });
    const csv = () => view.container.querySelector('a[href*="exportar.csv"]').getAttribute('href');
    assert.equal(csv(), '/erp/juridico/vencimentos/exportar.csv?status=aberta');

    await change(view.container.querySelector('select[name="kind"]'), 'contrato');
    assert.deepEqual(calls().at(-1), ['get', '/erp/juridico/vencimentos', { kind: 'contrato' }]);
    assert.equal(csv(), '/erp/juridico/vencimentos/exportar.csv?status=aberta&kind=contrato');

    await change(view.container.querySelector('select[name="status"]'), 'todas');
    assert.deepEqual(calls().at(-1), ['get', '/erp/juridico/vencimentos', { status: 'todas', kind: 'contrato' }]);
});

await test('the fees page of a sealed case has one title and never names the case', async () => {
    const view = await render(Fees, {
        legal_case: {
            id: 9,
            title: 'Nome Sigiloso',
            case_number: null,
            is_sealed: true,
            status: 'active',
            contact_id: null,
        },
        agreements: [],
        events: [],
        reciprocal: [],
        destaque_requests: [],
        members: [],
        accounts: [],
        can_manage: false,
        can_cancel: false,
    });
    assert.equal(view.container.querySelectorAll('h1').length, 1);
    assert.match(view.container.textContent, /Processo restrito/);
    assert.equal(view.container.textContent.includes('Nome Sigiloso'), false);
});

await test('a fee form stays folded until its button is pressed', async () => {
    const view = await render(Fees, {
        legal_case: { id: 9, title: 'Lima x Banco', case_number: null, is_sealed: false, status: 'active' },
        agreements: [],
        events: [],
        reciprocal: [],
        destaque_requests: [],
        members: [],
        accounts: [],
        can_manage: true,
        can_cancel: false,
    });
    assert.equal(view.container.querySelectorAll('form').length, 0);
    await act(() => button('Nova versão do acordo', view.container).click());
    const form = view.container.querySelector('form');
    assert.equal(form.getAttribute('action'), '/erp/juridico/cases/9/honorarios/acordos');
    assert.equal(Boolean(form.querySelector('[name="effective_on"]')), true);
});

const HEARING = {
    id: 5,
    legal_case_id: 9,
    case_title: 'Lima x Banco',
    case_number: null,
    hearing_type: 'conciliation',
    date: '2027-02-01',
    start_time: '10:00',
    end_time: null,
    starts_local: '2027-02-01T10:00',
    ends_local: '',
    mode: 'virtual',
    location: null,
    link: null,
    status: 'scheduled',
    responsible_user_id: null,
    responsible_name: null,
    outcome_notes: null,
};

await test('deleting a hearing asks first and keeps the same request', async () => {
    const view = await render(Hearings, {
        filters: { kind: null, status: null, responsible_user_id: null, legal_case_id: null, from: null, to: null },
        period: { start: '2026-12-22', end: '2027-03-22' },
        today: '2026-12-22',
        hearings: [HEARING],
        examinations: [],
        cases: [{ id: 9, title: 'Lima x Banco', case_number: null }],
        members: [],
        permissions: { can_manage: true, can_create_deadlines: false },
    });
    assert.equal(view.container.querySelectorAll('h1').length, 1);
    await act(() => view.container.querySelector('button[aria-label^="Editar audiência"]').click());
    const confirmation = () => [...document.querySelectorAll('dialog[open]')].at(-1);
    await act(() => button('Excluir').click());
    await act(() => button('Cancelar', confirmation()).click());
    assert.equal(calls().length, 0);

    await act(() => button('Excluir').click());
    await act(() => button('Excluir', confirmation()).click());
    assert.deepEqual(calls(), [['delete', '/erp/juridico/audiencias/5']]);
});

const options = () => globalThis.__INERTIA_POST_OPTIONS__;
const dialogIsOpen = () => Boolean(document.querySelector('dialog[open] textarea'));

await test('a rejection in flight is not sent twice; an error keeps the dialog, success closes it', async () => {
    const view = await render(Suggestions, { suggestions: [SUGGESTION], can_manage: true });
    await act(() => button('Rejeitar', view.container).click());
    const send = () => act(() => button('Rejeitar sugestão').click());
    await send();
    await send();
    assert.equal(calls().length, 1);
    assert.equal(button('Cancelar', document.querySelector('dialog[open]')).disabled, true);

    await act(() => {
        options().onError({ reason: 'Use no máximo 1000 caracteres.' });
        options().onFinish();
    });
    assert.match(document.querySelector('dialog[open]').textContent, /no máximo 1000/);

    await send();
    assert.equal(calls().length, 2);
    await act(() => {
        options().onSuccess();
        options().onFinish();
    });
    assert.equal(dialogIsOpen(), false);
});

const ENTRY = { ...SUGGESTION, revision: 1, is_global: false, status: 'active', change_reason: null };

await test('revoking keeps page state only on errors and is not sent twice', async () => {
    const view = await render(Calendar, {
        entries: [ENTRY],
        courts: [],
        filters: { court_id: null, year: 2026 },
        pending_suggestions: 0,
        can_manage: true,
    });
    await act(() => button('Revogar', view.container).click());
    await change(document.querySelector('dialog[open] textarea'), 'Ato revogado');
    const send = () => act(() => button('Revogar entrada').click());
    await send();
    await send();
    assert.deepEqual(calls(), [['post', '/erp/juridico/calendario/3/revogacao']]);
    assert.equal(options().preserveState, 'errors');
});
