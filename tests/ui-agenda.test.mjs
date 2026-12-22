// Agenda & Tarefas (#395): the board and its moves, the week and list, and what opens from them.
import assert from 'node:assert/strict';
import { after, test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { act, installDom, mount } from './support/dom.mjs';
import { setPage } from './support/inertia-stub.mjs';

installDom();
const React = await import('react');
const h = React.createElement;
const alias = { '@inertiajs/react': 'tests/support/inertia-visits-stub.mjs' };
const AGENDA = 'resources/js/components/agenda';
const { default: AgendaPage } = await bundle('resources/js/pages/Erp/Agenda/Index.tsx', 'ui-agenda-page', alias);
const { blocksOf, hoursOf } = await bundle(`${AGENDA}/week/layout.ts`, 'ui-agenda-layout');
const { itemsInWords, itemsOn, timeOn } = await bundle(`${AGENDA}/kinds.ts`, 'ui-agenda-kinds');
const { nearDate, periodInWords } = await bundle(`${AGENDA}/dates.ts`, 'ui-agenda-dates');

const TODAY = '2026-12-22';

const task = (id, status, extra = {}) => ({
    id,
    title: `Tarefa ${id}`,
    description: null,
    area: 'law',
    status,
    priority: 'normal',
    due_on: null,
    assignee_id: null,
    assignee_name: null,
    legal_case_id: null,
    case_title: null,
    completed_at: null,
    ...extra,
});

const item = (kind, id, date, extra = {}) => ({
    kind,
    id,
    title: `Item ${id}`,
    area: 'law',
    date,
    legal_case_id: 70,
    case_title: 'Souza x Banco Azul',
    responsible_user_id: 1,
    responsible_name: 'Helena Duarte',
    ...extra,
});
const appointment = (id, from, to, extra = {}) =>
    item('appointment', id, from.slice(0, 10), {
        end_date: to.slice(0, 10),
        start_time: from.slice(11),
        end_time: to.slice(11),
        starts_local: from,
        ends_local: to,
        all_day: false,
        location: null,
        notes: null,
        ...extra,
    });

const TASKS = [
    task(2, 'in_progress', { due_on: '2026-12-21', priority: 'high' }),
    task(1, 'todo', {
        due_on: TODAY,
        assignee_id: 1,
        assignee_name: 'Helena Duarte',
        case_title: 'Souza x Banco Azul',
    }),
    task(4, 'done', { due_on: '2026-12-18' }),
    task(3, 'todo'),
];

const PAGE = {
    firm: { id: 1, name: 'Souza Advogados' },
    route_area: 'law',
    filters: { area: 'law', view: 'board', assignee: null, from: null, to: null, legal_case_id: null, week: null },
    range: { start: TODAY, end: '2027-01-21' },
    today: TODAY,
    tasks: TASKS,
    items: [],
    members: [{ id: 1, name: 'Helena Duarte' }],
    cases: [],
    current_user_id: 1,
    permissions: { can_manage: true, can_view_cases: true },
};

const calls = () => globalThis.__INERTIA_CALLS__;
const textOf = (element) => element?.textContent ?? '';
const press = (element) => act(() => element.click());
const nameOf = (element) => element.getAttribute('aria-label') ?? element.textContent;
const buttonNamed = (root, name) => [...root.querySelectorAll('button')].find((button) => nameOf(button) === name);
const openDialog = () => [...document.querySelectorAll('dialog[open]')].at(-1);

/** The week keeps a clock running, so no page may outlive its test. */
let leave = async () => undefined;
after(() => leave());

/** The page without the shell around it, and how to give it what the server answers next. */
async function render(overrides = {}) {
    await leave();
    installDom();
    globalThis.__INERTIA_HELD__ = undefined;
    setPage({ url: '/erp/juridico/agenda', props: { auth: { user: { name: 'Ana' }, permissions: [] } } });
    const props = { ...PAGE, ...overrides };
    const { container, rerender, unmount } = await mount(h(AgendaPage, props));
    leave = unmount;
    return {
        page: container.querySelector('main'),
        serve: (next) => rerender(h(AgendaPage, { ...props, ...next })),
    };
}

/** The titles standing in one column, from top to bottom. */
const column = (page, lane) => [...page.querySelectorAll(`article[data-lane="${lane}"] h3`)].map((h3) => textOf(h3));
const cardOf = (page, title) => [...page.querySelectorAll('article')].find((card) => textOf(card).includes(title));

await test('the board sorts tasks into columns and says what matters about them', async () => {
    const { page } = await render();
    assert.deepEqual(column(page, 'todo'), ['Tarefa 1', 'Tarefa 3']);
    assert.deepEqual(column(page, 'in_progress'), ['Tarefa 2']);
    assert.deepEqual(column(page, 'done'), ['Tarefa 4']);
    const headings = [...page.querySelectorAll('h2')].map((heading) => textOf(heading));
    assert.deepEqual(headings, ['A fazer 2', 'Em andamento 1', 'Concluída 1']);
    assert.equal(textOf(page.querySelector('header h1 + div')), '3 em aberto, 1 atrasada, 1 vence hoje');

    const words = (title) => textOf(cardOf(page, title));
    assert.equal(words('Tarefa 1').includes('Vence hoje'), true);
    assert.equal(words('Tarefa 1').includes('Souza x Banco Azul'), true);
    assert.equal(cardOf(page, 'Tarefa 1').querySelectorAll('[role="img"][aria-label="Helena Duarte"]').length, 1);
    assert.equal(words('Tarefa 2').includes('Venceu 21 dez'), true);
    assert.equal(words('Tarefa 2').includes('Alta'), true);
    assert.equal(words('Tarefa 3').includes('Normal'), false);
    assert.equal(words('Tarefa 4').includes('Venceu'), false);
});

await test('a task moves by its menu at once, and the move is said out loud', async () => {
    const { page, serve } = await render();
    globalThis.__INERTIA_HELD__ = [];
    await press(buttonNamed(page, 'Ações da tarefa Tarefa 1'));
    const choices = [...page.querySelectorAll('[role="menuitem"]')].map((choice) => textOf(choice));
    assert.deepEqual(choices, ['Editar', 'Mover para Em andamento', 'Mover para Concluída']);

    const card = cardOf(page, 'Tarefa 1');
    await press([...page.querySelectorAll('[role="menuitem"]')][1]);
    assert.deepEqual(calls().at(-1), ['patch', '/erp/agenda/tasks/1/status', { status: 'in_progress' }]);
    assert.deepEqual(column(page, 'in_progress'), ['Tarefa 2', 'Tarefa 1']);
    assert.equal(cardOf(page, 'Tarefa 1') === card, true, 'the card is moved, not drawn again');
    assert.equal(nameOf(document.activeElement), 'Ações da tarefa Tarefa 1');

    await serve({ tasks: TASKS.map((one) => (one.id === 1 ? { ...one, status: 'in_progress' } : one)) });
    await act(() => globalThis.__INERTIA_HELD__.shift()());
    assert.deepEqual(column(page, 'in_progress'), ['Tarefa 2', 'Tarefa 1']);
    const said = [...page.querySelectorAll('[role="status"]')].map((status) => textOf(status));
    assert.equal(said.includes('Tarefa “Tarefa 1” movida para Em andamento.'), true);
});

await test('a move the server refuses goes back to where it was', async () => {
    const { page } = await render();
    globalThis.__INERTIA_HELD__ = [];
    await press(buttonNamed(page, 'Ações da tarefa Tarefa 3'));
    await press([...page.querySelectorAll('[role="menuitem"]')][2]);
    assert.deepEqual(column(page, 'done'), ['Tarefa 4', 'Tarefa 3']);
    await act(() => globalThis.__INERTIA_HELD__.shift()({ errors: { status: 'Selecione uma coluna válida.' } }));
    assert.deepEqual(column(page, 'todo'), ['Tarefa 1', 'Tarefa 3']);
    assert.equal(textOf(document.querySelector('[role="alert"]')).includes('Não foi possível mover a tarefa.'), true);
});

await test('a card dragged over a column stands there, and dropping it moves the task', async () => {
    const { page } = await render();
    const drag = (target, type) =>
        act(async () => {
            const event = new window.Event(type, { bubbles: true, cancelable: true });
            event.dataTransfer = { setData() {}, effectAllowed: '', dropEffect: '' };
            target.dispatchEvent(event);
            await new Promise((done) => window.requestAnimationFrame(done));
        });
    const lane = page.querySelector('div[data-lane="done"]');
    await drag(cardOf(page, 'Tarefa 3'), 'dragstart');
    await drag(lane, 'dragover');
    assert.deepEqual(column(page, 'done'), ['Tarefa 4', 'Tarefa 3']);
    assert.equal(calls().length, 0);
    await drag(cardOf(page, 'Tarefa 3'), 'dragend');
    assert.deepEqual(column(page, 'todo'), ['Tarefa 1', 'Tarefa 3']);

    await drag(cardOf(page, 'Tarefa 3'), 'dragstart');
    await drag(lane, 'dragover');
    await drag(lane, 'drop');
    assert.deepEqual(calls(), [['patch', '/erp/agenda/tasks/3/status', { status: 'done' }]]);
});

await test('a card opens its task, and deleting asks before it does', async () => {
    const { page } = await render();
    await press(cardOf(page, 'Tarefa 1').querySelector('h3 button'));
    const form = openDialog();
    assert.equal(form.querySelector('#task-title').value, 'Tarefa 1');
    assert.equal(form.querySelector('#task-due-on').value, TODAY);

    await press(buttonNamed(form, 'Excluir tarefa'));
    assert.equal(textOf(openDialog()).includes('Excluir esta tarefa?'), true);
    await press(buttonNamed(openDialog(), 'Cancelar'));
    assert.equal(calls().length, 0);
    assert.equal(form.open, true);

    await press(buttonNamed(form, 'Excluir tarefa'));
    await press(buttonNamed(openDialog(), 'Excluir tarefa'));
    assert.deepEqual(calls().at(-1).slice(0, 2), ['delete', '/erp/agenda/tasks/1']);
    assert.equal(document.querySelectorAll('dialog[open]').length, 0);
});

await test('another view keeps the filters, and a week leaves the chosen days behind', async () => {
    const filters = { ...PAGE.filters, assignee: 'me', from: '2026-12-01' };
    const { page } = await render({ filters });
    globalThis.__INERTIA_HELD__ = [];
    await press(buttonNamed(page, 'Lista'));
    assert.deepEqual(calls().at(-1), [
        'get',
        '/erp/juridico/agenda',
        { assignee: 'me', from: '2026-12-01', view: 'list' },
    ]);
    assert.equal(buttonNamed(page, 'Lista').getAttribute('aria-pressed'), 'true');
    assert.equal(page.querySelectorAll('article').length, TASKS.length, 'the board stays until the list is there');
    await press(buttonNamed(page, 'Semana'));
    assert.deepEqual(calls().at(-1), ['get', '/erp/juridico/agenda', { assignee: 'me', view: 'week' }]);
});

await test('the week opens what is edited here as a form and the rest as facts', async () => {
    const items = [
        item('deadline', 11, TODAY, { deadline_date: 'fatal', deadline_kind: 'procedural', publication_review_id: 7 }),
        appointment(5, `${TODAY}T10:00`, `${TODAY}T11:30`),
    ];
    const week = { ...PAGE.filters, view: 'week' };
    const { page } = await render({ filters: week, range: { start: '2026-12-21', end: '2026-12-27' }, items });
    const tile = (title) => [...page.querySelectorAll('section button')].find((b) => textOf(b).includes(title));
    assert.equal(page.querySelectorAll('section section').length, 7);

    await press(tile('Item 11'));
    const link = openDialog().querySelector('a[href="/erp/juridico/prazos/11"]');
    assert.equal(textOf(link), 'Abrir prazo');
    assert.equal(openDialog().querySelectorAll('a[href="/erp/juridico/prazos/revisoes-publicacao/7"]').length, 1);
    await press(buttonNamed(openDialog(), 'Fechar'));

    await press(tile('Item 5'));
    assert.equal(openDialog().querySelector('#appointment-starts-at').value, `${TODAY}T10:00`);
});

await test('whoever may only read gets no way to change anything', async () => {
    const { page } = await render({ permissions: { can_manage: false, can_view_cases: true } });
    assert.equal(textOf(page).includes('Seu perfil permite apenas visualizar a agenda.'), true);
    assert.equal(page.querySelectorAll('[aria-haspopup="menu"], [draggable="true"]').length, 0);
    await press(cardOf(page, 'Tarefa 1'));
    assert.equal(openDialog().querySelectorAll('input, select, textarea').length, 0);
    assert.equal(textOf(openDialog()).includes('terça-feira, 22 de dezembro de 2026'), true);
});

await test('longer appointments cover their days, and midnight belongs to the day before', () => {
    const trip = appointment(1, '2026-12-22T14:00', '2026-12-24T12:00');
    const party = appointment(2, '2026-12-22T20:00', '2026-12-23T00:00');
    const on = (day) => itemsOn([trip, party], day).map(({ id }) => id);
    assert.deepEqual([on('2026-12-22'), on('2026-12-23'), on('2026-12-24')], [[1, 2], [1], [1]]);
    assert.equal(timeOn(trip, '2026-12-22'), 'a partir das 14:00');
    assert.equal(timeOn(trip, '2026-12-23'), 'Dia inteiro');
    assert.equal(timeOn(trip, '2026-12-24'), 'até 12:00');
    assert.equal(blocksOf([trip]).length, 0, 'it has no single hour to stand at');
    assert.deepEqual(hoursOf([party]), { from: 8, to: 24 });
});

await test('things at the same time stand side by side, and only those', () => {
    const items = [
        appointment(1, `${TODAY}T09:00`, `${TODAY}T11:00`),
        appointment(2, `${TODAY}T10:00`, `${TODAY}T10:15`),
        item('hearing', 3, TODAY, { start_time: '10:30', end_time: null }),
        appointment(4, `${TODAY}T14:00`, `${TODAY}T15:00`),
    ];
    const places = blocksOf(items).map(({ item: { id }, column: side, columns }) => [id, side, columns]);
    assert.deepEqual(places, [
        [1, 0, 2],
        [2, 1, 2],
        [3, 1, 2],
        [4, 0, 1],
    ]);
});

await test('counts and dates read as people say them', () => {
    const deadline = (id, deadline_date) => item('deadline', id, TODAY, { deadline_date });
    const mixed = [deadline(1, 'soft'), deadline(1, 'fatal'), item('hearing', 2, TODAY), item('task', 3, TODAY)];
    assert.equal(itemsInWords(mixed), '2 prazos (1 fatal), 1 audiência, 1 tarefa');
    assert.equal(itemsInWords([deadline(1, 'fatal')]), '1 prazo fatal');
    assert.equal(itemsInWords([deadline(1, 'soft'), deadline(2, 'soft')]), '2 prazos internos');
    assert.equal(periodInWords('2026-12-21', '2026-12-27'), '21 a 27 de dezembro de 2026');
    assert.equal(periodInWords('2026-11-30', '2026-12-06'), '30 de novembro a 6 de dezembro de 2026');
    assert.equal(periodInWords('2026-12-28', '2027-01-03'), '28 de dezembro de 2026 a 3 de janeiro de 2027');
    assert.equal(nearDate('2027-01-08', TODAY), '8 jan');
    assert.equal(nearDate('2025-12-18', TODAY), '18 dez 2025');
});
