// Pieces around a list, shared by every module (#391): filter bar, segmented control, section, tile.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { act, installDom, key, mount } from './support/dom.mjs';

const STUB = { '@inertiajs/react': 'tests/support/inertia-stub.mjs' };

installDom();
const React = await import('react');
const ui = await bundle('resources/js/components/ui/index.ts', 'ui-lists', STUB);
const h = React.createElement;

const visits = () => globalThis.__INERTIA_CALLS__;
const pause = (ms) => act(() => new Promise((resolve) => setTimeout(resolve, ms)));

function start() {
    installDom();
    globalThis.__INERTIA_CALLS__ = [];
}

function change(element, value) {
    const prototype = element.tagName === 'SELECT' ? window.HTMLSelectElement : window.HTMLInputElement;
    Object.getOwnPropertyDescriptor(prototype.prototype, 'value').set.call(element, value);
    element.dispatchEvent(new window.Event(element.tagName === 'SELECT' ? 'change' : 'input', { bubbles: true }));
}

const AREAS = [
    { value: 'all', label: 'Todas as áreas' },
    { value: 'crm', label: 'CRM' },
];

function TaskFilters({ current }) {
    const filters = ui.useFilters('/erp/tarefas', current, { defaults: { area: 'all' }, fixed: { view: 'board' } });
    return h(
        ui.FilterBar,
        { label: 'Filtrar tarefas', filters, summary: '3 tarefas' },
        h(ui.FilterSearch, { name: 'q', label: 'Buscar', placeholder: 'Título' }),
        h(
            ui.FilterGroup,
            null,
            h(ui.FilterSelect, { name: 'area', label: 'Área', options: AREAS }),
            h(ui.FilterDate, { name: 'from', label: 'Vencimento de' }),
        ),
        h(ui.FilterToggle, { name: 'mine', label: 'Só minhas' }),
    );
}

const NOTHING = { q: '', area: 'all', from: null, mine: false };
const mountFilters = async (current = {}) =>
    (await mount(h(TaskFilters, { current: { ...NOTHING, ...current } }))).container;

await test('filter bar: a choice, a date or a switch applies at once and keeps the kind of list', async () => {
    start();
    const bar = await mountFilters();
    assert.equal(bar.querySelector('form').getAttribute('aria-label'), 'Filtrar tarefas');
    assert.equal(bar.querySelector('[role="status"]').textContent, '3 tarefas');
    assert.equal(bar.querySelector('button[aria-label="Limpar filtros"]'), null, 'nothing to clear yet');
    await act(() => change(bar.querySelector('select[name="area"]'), 'crm'));
    await act(() => change(bar.querySelector('input[name="from"]'), '2027-01-10'));
    const mine = [...bar.querySelectorAll('button')].find((button) => button.textContent === 'Só minhas');
    await act(() => mine.click());
    assert.equal(mine.getAttribute('aria-pressed'), 'true');
    assert.deepEqual(visits(), [
        ['get', '/erp/tarefas', { area: 'crm', view: 'board' }],
        ['get', '/erp/tarefas', { area: 'crm', from: '2027-01-10', view: 'board' }],
        ['get', '/erp/tarefas', { area: 'crm', from: '2027-01-10', mine: 'true', view: 'board' }],
    ]);
});

await test('filter bar: typing waits for a pause, and Enter does not wait', async () => {
    start();
    const bar = await mountFilters();
    const search = bar.querySelector('input[type="search"]');
    for (const text of ['a', 'al', 'ali']) await act(() => change(search, text));
    assert.deepEqual(visits(), [], 'no request per letter');
    await pause(400);
    assert.deepEqual(visits(), [['get', '/erp/tarefas', { q: 'ali', view: 'board' }]]);
    await act(() => change(search, 'alimentos'));
    await act(() => bar.querySelector('form').requestSubmit());
    await pause(400);
    assert.equal(visits().length, 2, 'Enter applies once');
    assert.deepEqual(visits()[1][2], { q: 'alimentos', view: 'board' });
});

await test('filter bar: a pending search does not call back someone who is leaving', async () => {
    start();
    const search = (await mountFilters()).querySelector('input[type="search"]');
    const visit = (init) => new window.CustomEvent('inertia:before', { detail: { visit: init } });
    await act(() => change(search, 'ali'));
    document.dispatchEvent(visit({ async: true }));
    await pause(400);
    assert.equal(visits().length, 1, 'a visit in the background changes nothing');
    await act(() => change(search, 'alimentos'));
    document.dispatchEvent(visit({ async: false }));
    await pause(400);
    assert.equal(visits().length, 1, 'the case that was opened stays the destination');
});

await test('filter bar: clearing goes back to the defaults, and a default counts as no filter', async () => {
    start();
    const bar = await mountFilters({ q: 'ação', area: 'crm' });
    const area = bar.querySelector('select[name="area"]');
    assert.match(area.closest('label').textContent, /^Área\s*CRM/, 'the choice is in sight');
    await act(() => bar.querySelector('button[aria-label="Limpar filtros"]').click());
    assert.deepEqual(visits(), [['get', '/erp/tarefas', { view: 'board' }]]);
    assert.equal(area.value, 'all');
    assert.equal(bar.querySelector('input[type="search"]').value, '');
    assert.equal(bar.querySelector('button[aria-label="Limpar filtros"]'), null);
    assert.equal(document.activeElement?.name, 'q', 'the focus does not go away with the button');
});

await test('segmented: the choice is announced, as a pressed button or as the current page', async () => {
    start();
    const chosen = [];
    const options = [
        { value: 'list', label: 'Lista' },
        { value: 'board', label: h('svg'), name: 'Quadro' },
    ];
    const props = { label: 'Exibição', value: 'list', options, onChange: (value) => chosen.push(value) };
    const { container } = await mount(h(ui.Segmented, props));
    const [list, board] = container.querySelectorAll('[role="group"][aria-label="Exibição"] button');
    assert.deepEqual(
        [list, board].map((button) => button.getAttribute('aria-pressed')),
        ['true', 'false'],
    );
    assert.equal(board.getAttribute('aria-label'), 'Quadro', 'an icon alone still has a name');
    await act(() => board.click());
    assert.deepEqual(chosen, ['board']);
    const items = [
        { href: '/erp/agenda?view=board', label: 'Quadro', current: false },
        { href: '/erp/agenda?view=week', label: 'Semana', current: true },
    ];
    const pages = await mount(h(ui.SegmentedLinks, { label: 'Visualização', items, name: 'agenda-view' }));
    const current = pages.container.querySelectorAll('nav[aria-label="Visualização"] a[aria-current="page"]');
    assert.deepEqual(
        [...current].map((link) => link.textContent),
        ['Semana'],
    );
});

await test('section and tile: named by their words; the whole tile leads to what explains it', async () => {
    start();
    const { container } = await mount(
        h(
            'div',
            null,
            h(ui.Section, { title: 'Próximos prazos', description: 'Dias úteis.' }, 'Conteúdo'),
            h(ui.Stat, { label: 'A receber', value: 'R$ 184,3 mil', hint: '4 parcelas', href: '/erp/financeiro' }),
            h(ui.Stat, { label: 'Horas na semana', value: '31h20', as: 'h3' }),
        ),
    );
    const section = container.querySelector('section');
    const heading = document.getElementById(section.getAttribute('aria-labelledby'));
    assert.deepEqual([heading.tagName, heading.textContent], ['H2', 'Próximos prazos']);
    const link = container.querySelector('a');
    assert.equal(link.getAttribute('href'), '/erp/financeiro');
    assert.match(link.textContent, /A receber.*184,3 mil.*4 parcelas/);
    assert.equal(container.querySelectorAll('a').length, 1, 'a tile without an address is not a link');
    assert.equal(container.querySelector('h3').textContent, 'Horas na semana', 'a tile can be found by its heading');
});

const focusedText = () => document.activeElement?.textContent;

await test('menu: arrows and letters walk the actions, choosing one closes it, Escape gives the focus back', async () => {
    start();
    const done = [];
    const items = [
        { label: 'Registrar pagamento', onSelect: () => done.push('pagar') },
        false,
        { label: 'Baixar recibo', href: '/erp/recibo.pdf', download: true },
        { label: 'Indisponível', disabled: true },
        { label: 'Cancelar título', tone: 'danger', separated: true, onSelect: () => done.push('cancelar') },
    ];
    const { container } = await mount(h(ui.Menu, { label: 'Ações do título 12', items }));
    const button = container.querySelector('button');
    assert.equal(button.getAttribute('aria-label'), 'Ações do título 12');
    assert.equal(button.getAttribute('aria-expanded'), 'false');
    await act(() => button.click());
    const menu = document.getElementById(button.getAttribute('aria-controls'));
    assert.equal(menu.getAttribute('role'), 'menu');
    assert.equal(menu.querySelectorAll('[role="menuitem"]').length, 4);
    assert.equal(focusedText(), 'Registrar pagamento');
    await act(() => key(document.activeElement, 'ArrowDown'));
    assert.equal(focusedText(), 'Baixar recibo');
    await act(() => key(document.activeElement, 'ArrowDown'));
    assert.equal(focusedText(), 'Cancelar título', 'a disabled action is passed over');
    await act(() => key(document.activeElement, 'r'));
    assert.equal(focusedText(), 'Registrar pagamento');
    const escape = new window.KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true });
    await act(() => document.activeElement.dispatchEvent(escape));
    assert.equal(escape.defaultPrevented, true, 'a dialog around the menu does not close with it');
    assert.equal(button.getAttribute('aria-expanded'), 'false');
    assert.equal(document.activeElement === button, true);
    await act(() => button.click());
    await act(() => key(document.activeElement, 'End'));
    await act(() => document.activeElement.click());
    assert.deepEqual(done, ['cancelar']);
    assert.equal(container.querySelector('[role="menu"]'), null);
});

await test('menu: without anything to do there is no button', async () => {
    start();
    const { container } = await mount(h(ui.Menu, { label: 'Ações', items: [false, null] }));
    assert.equal(container.childElementCount, 0);
});

await test('facts: what is known, and one line for what is not', async () => {
    start();
    const items = [
        { label: 'Tribunal', value: 'TJSP' },
        { label: 'Vara', value: null },
        { label: 'Parcelas', value: 0 },
        { label: 'Comarca', value: '' },
    ];
    const { container } = await mount(h(ui.Facts, { items }));
    assert.deepEqual(
        [...container.querySelectorAll('dt')].map((term) => term.textContent),
        ['Tribunal', 'Parcelas'],
    );
    assert.equal(container.querySelector('p').textContent, 'Não informado: vara e comarca.');
});

await test('initials and dates: short to the eye, whole to a screen reader', async () => {
    start();
    assert.equal(ui.initialsOf('Helena Beatriz da Costa'), 'HC');
    assert.equal(ui.initialsOf('Ana de Sá'), 'AS');
    assert.equal(ui.initialsOf(null), '?');
    const { container } = await mount(
        h('div', null, h(ui.Avatar, { name: 'Ana de Sá', named: true }), h(ui.DateBlock, { date: '2027-02-03' })),
    );
    assert.equal(container.querySelector('[role="img"]').getAttribute('aria-label'), 'Ana de Sá');
    const date = container.querySelector('time');
    assert.deepEqual([date.getAttribute('datetime'), date.textContent], ['2027-02-03', '3 fev']);
});

await test('filter bar: a date filter can ask for a month', async () => {
    start();
    const view = await mount(
        h(() => {
            const filters = ui.useFilters('/erp/faturas', { month: null });
            return h(
                ui.FilterBar,
                { label: 'Filtrar faturas', filters },
                h(ui.FilterDate, { name: 'month', label: 'Competência', type: 'month' }),
            );
        }),
    );
    const input = view.container.querySelector('input[name="month"]');
    assert.equal(input.type, 'month');
    await act(() => change(input, '2026-12'));
    assert.deepEqual(visits(), [['get', '/erp/faturas', { month: '2026-12' }]]);
});
