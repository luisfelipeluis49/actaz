// Sharing a case, its closing date, a second case with one CNJ number, and the pickers of a document (#519).
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { act, installDom, mount } from './support/dom.mjs';
import { setPage } from './support/inertia-stub.mjs';

installDom();
const React = await import('react');
const alias = { '@inertiajs/react': 'tests/support/inertia-stub.mjs' };
const load = async (path, name) => (await bundle(`resources/js/${path}`, name, alias)).default;
const [AccessPanel, CaseForm, MissingClosingDates, Generate] = await Promise.all([
    load('components/law/cases/CaseAccessPanel.tsx', 'ui-case-access'),
    load('pages/Erp/Law/Cases/Form.tsx', 'ui-case-access-form'),
    load('pages/Erp/Law/Cases/MissingClosingDates.tsx', 'ui-case-closing'),
    load('pages/Erp/Law/DocumentTemplateGenerate.tsx', 'ui-template-generate'),
]);
const h = React.createElement;

async function render(element, props = {}) {
    installDom();
    globalThis.__INERTIA_FORM_ERRORS__ = undefined;
    const user = { id: 1, name: 'Ana Souza', email: 'ana@escritorio.test' };
    setPage({ url: '/erp', props: { auth: { user, permissions: [] }, errors: {}, ...props } });
    return mount(element);
}

const body = () => document.body.textContent;
const field = (name) => document.querySelector(`[name="${name}"]`);
const button = (label) => [...document.querySelectorAll('button')].find((b) => b.textContent.trim() === label);
const click = (element) => act(() => element.click());
const change = (element, value) =>
    act(() => {
        element.value = value;
        element.dispatchEvent(new window.Event('change', { bubbles: true }));
    });

const person = (user_id, name, reason, until = null) => ({ user_id, name, reason, until });
const access = (extra = {}) => ({
    level: 'confidencial',
    can_manage: true,
    people: [person(1, 'Ana Souza', 'responsible'), person(2, 'Bruno Lima', 'member')],
    candidates: [{ id: 3, name: 'Carla Dias' }],
    ...extra,
});
const panel = (extra) => render(h(AccessPanel, { caseId: 5, userId: 1, access: access(extra) }));

await test('access: the panel names the people, and only a team member can be removed', async () => {
    const view = await panel({
        people: [...access().people, person(4, 'Davi Reis', 'emergency', '2026-12-26T12:00:00Z')],
    });
    assert.match(body(), /Ana SouzaResponsável/);
    assert.match(body(), /Davi ReisAcesso emergencial até/);
    const removable = [...document.querySelectorAll('button[aria-label^="Remover"]')];
    assert.deepEqual(
        removable.map((b) => b.getAttribute('aria-label')),
        ['Remover Bruno Lima da equipe'],
    );
    await click(button('Adicionar à equipe'));
    assert.equal(field('user_id').closest('form').getAttribute('action'), '/erp/juridico/cases/5/membros');
    await view.unmount();
});

await test('access: lowering the level asks for the reason, keeping it does not', async () => {
    const view = await panel();
    await click(button('Alterar nível'));
    assert.equal(field('reason'), null);
    await click(document.querySelector('input[type=radio][value="normal"]'));
    assert.ok(field('reason'));
    await view.unmount();
});

await test('access: who may not change it sees the people and no button', async () => {
    const view = await panel({ can_manage: false, candidates: [] });
    assert.match(body(), /Bruno Lima/);
    assert.equal(document.querySelectorAll('button').length, 0);
    await view.unmount();
});

const newCase = (extra = {}) =>
    render(
        h(CaseForm, {
            firm: { id: 1, name: 'Escritório Teste' },
            legal_case: null,
            suggestion: null,
            clients: [],
            members: [],
            practice_areas: [],
            client_polos: [],
            can_manage_sealed: true,
            default_level: 'confidencial',
            team_candidates: [{ id: 3, name: 'Carla Dias' }],
            ...extra,
        }),
    );

await test('case form: level and team belong to a new case that is not sealed', async () => {
    const view = await newCase();
    assert.equal(document.querySelector('input[type=radio][value="confidencial"]').checked, true);
    assert.equal(field('member_ids[]').value, '3');
    await click(document.querySelector('input[type=radio][value="normal"]'));
    assert.equal(field('member_ids[]'), null);
    await click(field('is_sealed'));
    assert.equal(field('confidentiality_level'), null);
    await view.unmount();
});

await test('case form: the closing date appears with today when the case ends', async () => {
    const view = await newCase();
    assert.equal(field('closed_on'), null);
    await change(field('status'), 'closed');
    const today = new Date().toLocaleDateString('sv-SE', { timeZone: 'America/Sao_Paulo' });
    assert.equal(field('closed_on').value, today);
    await view.unmount();
});

async function typeNumber(answer) {
    const asked = [];
    globalThis.fetch = async (url, options) => {
        asked.push([url, JSON.parse(options.body)]);
        return { ok: true, json: async () => answer };
    };
    await act(async () => {
        field('case_number').value = '1000123-35.2024.8.26.0100';
        field('case_number').dispatchEvent(new window.Event('focusout', { bubbles: true }));
        await new Promise((done) => setTimeout(done, 20));
    });
    return asked;
}

await test('case form: a known number is shown with its case and needs a tick', async () => {
    const view = await newCase();
    const asked = await typeNumber({ cases: [{ id: 9, title: 'Ação principal', status: 'active' }], hidden: null });
    assert.deepEqual(asked, [
        ['/erp/juridico/processos/mesmo-numero', { case_number: '1000123-35.2024.8.26.0100', case_id: null }],
    ]);
    const link = [...document.querySelectorAll('a')].find((a) => a.textContent === 'Ação principal');
    assert.equal(link.getAttribute('href'), '/erp/juridico/cases/9');
    assert.equal(field('confirm_same_number'), null);
    const tick = [...document.querySelectorAll('label')].find((label) => label.textContent.includes('mesmo número'));
    await click(tick.control ?? document.getElementById(tick.htmlFor));
    assert.equal(field('confirm_same_number').value, '1');
    // Another number, saved with Enter: the field was never left, and the old tick is gone.
    await act(() => {
        const number = field('case_number');
        Object.getOwnPropertyDescriptor(window.HTMLInputElement.prototype, 'value').set.call(number, '1000456');
        number.dispatchEvent(new window.Event('input', { bubbles: true }));
    });
    assert.equal(field('confirm_same_number'), null);
    await view.unmount();
});

await test('case form: a hidden case gives only the sentence of the server', async () => {
    const view = await newCase();
    await typeNumber({ cases: [], hidden: 'Fale com um administrador do escritório.' });
    assert.match(body(), /Fale com um administrador do escritório\./);
    assert.doesNotMatch(body(), /Já existe um processo com este número:/);
    await view.unmount();
});

const undated = (extra = {}) => ({
    id: 7,
    title: 'Inventário',
    case_number: null,
    status: 'closed',
    client_name: null,
    opened_on: '2015-01-01',
    ended_here_on: '2026-11-03',
    ...extra,
});
const closingPage = (row) =>
    render(
        h(MissingClosingDates, {
            firm: { id: 1, name: 'Escritório Teste' },
            cases: { data: [row], links: [] },
            today: '2026-12-25',
        }),
    );
const save = () => click(document.querySelector('button[aria-label="Salvar a data de Inventário"]'));

await test('closing dates: the proposed day is saved, and one that ends the retention asks first', async () => {
    const view = await closingPage(undated());
    await save();
    assert.deepEqual(globalThis.__INERTIA_CALLS__, [
        ['put', '/erp/juridico/cases/7/encerramento', { closed_on: '2026-11-03' }],
    ]);
    await view.unmount();

    const old = await closingPage(undated({ ended_here_on: '2019-01-01' }));
    await save();
    assert.deepEqual(globalThis.__INERTIA_CALLS__, []);
    assert.match(body(), /Esta data tem mais de 5 anos/);
    await click(button('Salvar e eliminar'));
    assert.equal(globalThis.__INERTIA_CALLS__.length, 1);
    await old.unmount();
});

await test('document: the pickers show the chosen case and client, and what is sent has both', async () => {
    const view = await render(
        h(Generate, {
            firm: { id: 1, name: 'Escritório Teste' },
            template_id: 4,
            template_name: 'Procuração',
            document_type: 'power_of_attorney',
            version_number: 1,
            fields: [{ name: 'cliente.nome', label: 'Nome', value: 'Maria Lima', status: 'preenchido' }],
            missing: [],
            legal_case: { id: 5, label: 'Ação de cobrança' },
            contact: { id: 3, label: 'Maria Lima' },
            case_has_client: true,
            request_id: 'pedido-0001',
        }),
    );
    const shown = [...document.querySelectorAll('input[role=combobox]')].map((input) => input.value);
    assert.deepEqual(shown, ['Ação de cobrança', 'Maria Lima']);
    await click(document.querySelector('main button[type=submit], form button[type=submit]'));
    assert.equal(globalThis.__INERTIA_DATA__.legal_case_id, 5);
    assert.equal(globalThis.__INERTIA_DATA__.contact_id, 3);
    await view.unmount();
});
