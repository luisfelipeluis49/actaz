// The CRM funnel (#395): a card moves by its menu or by dragging, and comes back when it may not stay.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { answerVisit, setPage } from './support/crm-inertia-stub.mjs';
import { act, installDom, key, mount } from './support/dom.mjs';

installDom();
const React = await import('react');
const alias = { '@inertiajs/react': 'tests/support/crm-inertia-stub.mjs' };
const { default: Funnel } = await bundle('resources/js/pages/Erp/Crm/Funnel.tsx', 'ui-crm-funnel', alias);

const stage = (id, name, kind = 'open', lawyer_only = false) => ({ id, name, kind, lawyer_only });
const STAGES = [
    stage(1, 'Novo'),
    stage(2, 'Triagem'),
    stage(3, 'Proposta', 'open', true),
    stage(4, 'Ganho', 'won', true),
    stage(5, 'Perdido', 'lost', true),
];

const card = (id, title, stage_id, extra = {}) => ({
    id,
    title,
    stage_id,
    contact_id: id + 100,
    contact_name: `Contato ${id}`,
    assistant_membership_id: null,
    practice_area: 'civil',
    responsible_member_id: null,
    responsible_name: null,
    age_days: 2,
    next_follow_up_on: null,
    follow_up_due: false,
    required_checklist_pending_count: 0,
    ...extra,
});

const LANE_WIDTH = 200;

/** happy-dom lays nothing out: each lane gets a place, side by side. */
function placeLanes() {
    [...document.querySelectorAll('[data-lane]')].forEach((lane, index) => {
        const left = index * LANE_WIDTH;
        lane.getBoundingClientRect = () => ({ left, right: left + LANE_WIDTH, top: 0, bottom: 600 });
    });
}

async function renderFunnel(props = {}) {
    installDom();
    globalThis.__HTTP__ = {};
    setPage({
        url: '/erp/crm/funil',
        props: { auth: { user: { name: 'Ana Souza', email: 'ana@escritorio.test' }, permissions: [] } },
    });
    const page = {
        firm: { name: 'Souza Advogados' },
        stages: STAGES,
        opportunities: [card(7, 'Inventário', 1), card(8, 'Divórcio', 2)],
        older_outcomes: [],
        recent_outcome_days: 90,
        members: [],
        can_move: true,
        assistant_member_id: 1,
        can_perform_legal_triage: true,
        can_manage_stages: true,
        can_manage_conflicts: false,
        can_manage_proposal_settings: false,
        ...props,
    };
    await mount(React.createElement(Funnel, page));
    placeLanes();
}

const laneOf = (id) => document.querySelector(`[data-card="${id}"]`)?.closest('[data-lane]')?.dataset.lane ?? null;
const countIn = (lane) => document.querySelector(`[data-lane="${lane}"] [data-count]`).textContent;
const visits = () => globalThis.__INERTIA_VISITS__.map(({ method, url, data }) => ({ method, url, data }));
/** What a live region of that role says now. */
const said = (role) =>
    [...document.querySelectorAll(`[role="${role}"]`)].map((node) => node.textContent).filter((words) => words !== '');
const item = (label) =>
    [...document.querySelectorAll('[role="menuitem"]')].find((node) => node.textContent.startsWith(label));
const openMenu = (id) => act(() => document.querySelector(`[data-card="${id}"] [aria-haspopup="menu"]`).click());

const pointer = (type, target, x) =>
    act(() => {
        const init = { bubbles: true, cancelable: true, button: 0, pointerType: 'mouse', clientX: x, clientY: 100 };
        target.dispatchEvent(new window.PointerEvent(type, init));
    });

async function drag(id, toLane) {
    const at = STAGES.findIndex((lane) => lane.id === toLane) * LANE_WIDTH + 50;
    await pointer('pointerdown', document.querySelector(`#opportunity-${id}`), 50);
    await pointer('pointermove', document, 80);
    await pointer('pointermove', document, at);
}

await test('Funnel: the menu moves a card at once and tells the server', async () => {
    await renderFunnel();
    await openMenu(7);
    await act(() => item('Mover para Triagem').click());
    assert.equal(laneOf(7), '2', 'the board does not wait for the answer');
    assert.equal(document.activeElement.id, 'opportunity-7', 'focus follows the card');
    assert.deepEqual(visits(), [
        {
            method: 'patch',
            url: '/erp/crm/funil/oportunidades/7/etapa',
            data: { stage_id: 2, loss_reason: null },
        },
    ]);
    await act(() => answerVisit('onSuccess'));
    assert.deepEqual(said('status'), ['“Inventário” foi movida para Triagem.']);
});

await test('Funnel: a refused move brings the card back with the reason', async () => {
    await renderFunnel();
    await openMenu(7);
    await act(() => item('Mover para Triagem').click());
    await act(() => answerVisit('onError', { stage_id: 'Etapa indisponível.' }));
    assert.equal(laneOf(7), '1');
    assert.deepEqual(said('alert'), ['Etapa indisponível.']);
});

await test('Funnel: the menu offers only the stages this person may use', async () => {
    await renderFunnel({ can_perform_legal_triage: false });
    await openMenu(7);
    const offered = [...document.querySelectorAll('[role="menuitem"]')].map((node) => node.textContent);
    assert.deepEqual(
        offered.filter((label) => label.startsWith('Mover')),
        ['Mover para Triagem'],
    );
});

await test('Funnel: a dragged card opens a gap where it would land and moves on release', async () => {
    await renderFunnel();
    await drag(7, 2);
    assert.equal(countIn(1), '0', 'it left its lane');
    assert.equal(countIn(2), '2', 'it counts where it would land');
    assert.deepEqual(visits(), [], 'nothing is sent while it is in the air');
    await pointer('pointerup', document, 250);
    assert.equal(laneOf(7), '2');
    assert.equal(visits()[0].data.stage_id, 2);
});

await test('Funnel: a card dropped where it may not go returns home', async () => {
    await renderFunnel({ can_perform_legal_triage: false });
    await drag(7, 3);
    await pointer('pointerup', document, 450);
    assert.equal(laneOf(7), '1');
    assert.deepEqual(visits(), []);
});

await test('Funnel: Escape cancels a drag', async () => {
    await renderFunnel();
    await drag(7, 2);
    await act(() => key(document, 'Escape'));
    await pointer('pointerup', document, 250);
    assert.equal(laneOf(7), '1');
    assert.deepEqual(visits(), []);
});

await test('Funnel: a press without a drag opens the card', async () => {
    await renderFunnel();
    const button = document.querySelector('#opportunity-7');
    await pointer('pointerdown', button, 50);
    await pointer('pointerup', document, 52);
    await act(() => button.click());
    const dialog = document.querySelector('dialog[open]');
    assert.equal(dialog.querySelector('h2').textContent, 'Inventário');
    assert.ok(dialog.querySelector('a[href="/erp/crm/oportunidades/7/propostas"]'), 'its proposals');
    assert.ok(dialog.querySelector('a[href="/erp/crm/contacts/107"]'), 'its contact');
});

await test('Funnel: a loss asks for the reason first', async () => {
    await renderFunnel();
    await openMenu(7);
    await act(() => item('Mover para Perdido').click());
    assert.equal(laneOf(7), '1', 'it waits for the reason');
    assert.deepEqual(visits(), []);
    const select = document.querySelector('dialog[open] select');
    await act(() => {
        Object.getOwnPropertyDescriptor(window.HTMLSelectElement.prototype, 'value').set.call(
            select,
            select.options[1].value,
        );
        select.dispatchEvent(new window.Event('change', { bubbles: true }));
    });
    const submit = document.querySelector('dialog[open] button[type="submit"]');
    await act(() => submit.click());
    assert.deepEqual(visits()[0].data, { stage_id: 5, loss_reason: select.options[1].value });
    assert.equal(countIn(5), '1', 'the folded lane counts it');
});

await test('Funnel: a win stopped by a conflict brings the card back and opens the report', async () => {
    await renderFunnel();
    await openMenu(7);
    await act(() => item('Mover para Ganho').click());
    assert.equal(countIn(4), '1');
    const report = {
        message: 'Conversão bloqueada por possível conflito de interesses.',
        hits: [
            {
                kind: 'exact_name',
                side: 'opposing_party',
                source: 'client',
                name: 'Mercado Lima',
                group: 0,
                contact_id: 12,
                cleared: false,
            },
        ],
        snapshot: 'x',
        unresolved: true,
        similar_names_available: true,
        can_clear: true,
    };
    let answer;
    await act(() => {
        answer = answerVisit('onHttpException', { status: 409, data: report });
    });
    assert.equal(answer, false, 'handled here: no error page');
    assert.equal(laneOf(7), '1');
    const dialog = document.querySelector('dialog[open]');
    assert.equal(dialog.querySelector('h2').textContent, 'Inventário');
    assert.ok(dialog.querySelector('[role="alert"]').textContent.includes('Mercado Lima'));
});

await test('Funnel: the filter by person also offers who left but still has a closed card', async () => {
    const former = { responsible_member_id: 9, responsible_name: 'Usuário removido (3f2a)' };
    await renderFunnel({
        members: [{ id: 7, name: 'Ana Souza' }],
        opportunities: [
            card(7, 'Inventário', 4, former),
            card(8, 'Divórcio', 2, { responsible_member_id: 7, responsible_name: 'Ana Souza' }),
        ],
    });
    const people = [...document.querySelector('select[name="responsavel"]').options].map(
        (option) => option.textContent,
    );
    assert.deepEqual(people.slice(1, 3), ['Ana Souza', 'Usuário removido (3f2a)']);
});
