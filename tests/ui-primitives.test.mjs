// Accessibility invariants of the shared primitives in resources/js/components/ui (#207).
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { act, installDom, key, mount } from './support/dom.mjs';

installDom();
const React = await import('react');
const ui = await bundle('resources/js/components/ui/index.ts', 'ui-primitives');
const h = React.createElement;

function reset() {
    return installDom();
}

function DialogHarness({ onClose }) {
    const [open, setOpen] = React.useState(false);
    const close = () => {
        onClose();
        setOpen(false);
    };
    return h(
        'div',
        null,
        h('button', { id: 'opener', onClick: () => setOpen(true) }, 'Abrir'),
        h(
            ui.Dialog,
            { open, onClose: close, title: 'Novo processo', description: 'Dados do processo.' },
            h('input', { 'aria-label': 'Número' }),
        ),
    );
}

await test('Dialog: native modal, labelled and described, Escape and backdrop close, focus restored', async () => {
    reset();
    let closes = 0;
    const view = await mount(h(DialogHarness, { onClose: () => closes++ }));
    const opener = view.container.querySelector('#opener');
    opener.focus();
    await act(() => opener.click());
    const dialog = view.container.querySelector('dialog');
    assert.equal(dialog.open, true);
    assert.equal(dialog.hasAttribute('role'), false, 'native <dialog> supplies the role');
    assert.equal(dialog.hasAttribute('aria-modal'), false);
    assert.equal(document.getElementById(dialog.getAttribute('aria-labelledby')).textContent, 'Novo processo');
    assert.equal(document.getElementById(dialog.getAttribute('aria-describedby')).textContent, 'Dados do processo.');
    assert.ok(dialog.contains(document.activeElement), 'focus moves into the dialog');
    assert.ok(dialog.querySelector('button[aria-label="Fechar"]'), 'pt-BR close button');
    await act(() => dialog.dispatchEvent(new window.Event('cancel', { cancelable: true })));
    assert.equal(closes, 1);
    assert.equal(dialog.open, false);
    assert.equal(document.activeElement, opener, 'focus returns to the opener');
    await act(() => opener.click());
    await act(() => dialog.dispatchEvent(new window.MouseEvent('click', { bubbles: true })));
    assert.equal(closes, 2, 'a click on the backdrop (the dialog itself) closes');
});

await test('Input: scrolling over a focused number field lets it go instead of changing it', async () => {
    reset();
    const heard = [];
    const field = (type) => h(ui.Input, { type, defaultValue: '5', onWheel: () => heard.push(type) });
    const fixed = h(ui.Input, { type: 'number', defaultValue: '7', readOnly: true });
    const view = await mount(h('div', null, field('number'), field('text'), fixed));
    const [number, text, readOnly] = view.container.querySelectorAll('input');
    const wheel = (target) => act(() => target.dispatchEvent(new window.Event('wheel', { bubbles: true })));
    number.focus();
    await wheel(number);
    assert.notEqual(document.activeElement, number, 'only a focused number field turns with the wheel');
    text.focus();
    await wheel(number);
    assert.equal(document.activeElement, text, 'the wheel over one field does not take the focus from another');
    await wheel(text);
    assert.equal(document.activeElement, text, 'a text field keeps the focus');
    readOnly.focus();
    await wheel(readOnly);
    assert.equal(document.activeElement, readOnly, 'a read-only field cannot change, so it keeps the focus');
    assert.deepEqual(heard, ['number', 'number', 'text'], "the caller's own handler still runs");
});

function TabsHarness() {
    return h(
        ui.Tabs,
        { defaultValue: 'dados' },
        h(
            ui.TabList,
            { label: 'Seções do processo' },
            h(ui.Tab, { value: 'dados' }, 'Dados'),
            h(ui.Tab, { value: 'prazos' }, 'Prazos'),
            h(ui.Tab, { value: 'docs' }, 'Documentos'),
        ),
        h(ui.TabPanel, { value: 'dados' }, 'A'),
        h(ui.TabPanel, { value: 'prazos' }, 'B'),
        h(ui.TabPanel, { value: 'docs' }, 'C'),
    );
}

await test('Tabs: roving tabindex and Left/Right/Home/End keyboard selection', async () => {
    reset();
    const view = await mount(h(TabsHarness));
    const list = view.container.querySelector('[role="tablist"]');
    const tabs = () => [...list.querySelectorAll('[role="tab"]')];
    const selected = () => tabs().findIndex((tab) => tab.getAttribute('aria-selected') === 'true');
    assert.equal(list.getAttribute('aria-label'), 'Seções do processo');
    assert.deepEqual(
        tabs().map((tab) => tab.tabIndex),
        [0, -1, -1],
    );
    for (const tab of tabs()) {
        const panel = document.getElementById(tab.getAttribute('aria-controls'));
        assert.equal(panel.getAttribute('role'), 'tabpanel');
        assert.equal(panel.getAttribute('aria-labelledby'), tab.id);
    }
    tabs()[0].focus();
    const steps = [
        ['ArrowRight', 1],
        ['End', 2],
        ['ArrowRight', 0],
        ['ArrowLeft', 2],
        ['Home', 0],
    ];
    for (const [name, expected] of steps) {
        await act(() => key(document.activeElement, name));
        assert.equal(selected(), expected, name);
        assert.equal(document.activeElement, tabs()[expected], `${name} moves focus`);
        assert.deepEqual(
            tabs().map((tab) => tab.tabIndex),
            tabs().map((_, i) => (i === expected ? 0 : -1)),
        );
    }
    const panels = [...view.container.querySelectorAll('[role="tabpanel"]')];
    assert.deepEqual(
        panels.map((panel) => panel.hidden),
        [false, true, true],
    );
});

function typeInto(input, value) {
    // Through the prototype setter, so React's value tracker sees a real change.
    Reflect.set(window.HTMLInputElement.prototype, 'value', value, input);
    input.dispatchEvent(new window.Event('input', { bubbles: true }));
}

await test('CommandMenu: Ctrl+K opens, accent-insensitive filtering, arrows, Enter and Escape', async () => {
    reset();
    const picked = [];
    const groups = [
        {
            id: 'nav',
            label: 'Navegação',
            items: [
                { id: 'cases', label: 'Processos', onSelect: () => picked.push('cases') },
                { id: 'deadlines', label: 'Prazos', keywords: ['agenda'], onSelect: () => picked.push('deadlines') },
            ],
        },
        {
            id: 'create',
            label: 'Criar',
            items: [
                { id: 'new-action', label: 'Nova ação', onSelect: () => picked.push('new-action') },
                { id: 'new-lead', label: 'Novo lead', onSelect: () => picked.push('new-lead') },
            ],
        },
    ];
    const view = await mount(h(ui.CommandMenu, { groups }));
    const dialog = view.container.querySelector('dialog');
    assert.equal(dialog.open, false);
    await act(() => key(document, 'k', { ctrlKey: true }));
    assert.equal(dialog.open, true);
    const input = dialog.querySelector('[role="combobox"]');
    assert.equal(document.activeElement, input, 'focus starts in the search field');
    const listbox = document.getElementById(input.getAttribute('aria-controls'));
    assert.equal(listbox.getAttribute('role'), 'listbox');
    assert.equal(listbox.querySelectorAll('[role="group"]').length, 2);
    const active = () => document.getElementById(input.getAttribute('aria-activedescendant'));
    assert.equal(active().textContent, 'Processos');
    assert.equal(active().getAttribute('aria-selected'), 'true');
    await act(() => key(input, 'ArrowDown'));
    assert.equal(active().textContent, 'Prazos');
    await act(() => key(input, 'ArrowUp'));
    await act(() => key(input, 'ArrowUp'));
    assert.equal(active().textContent, 'Novo lead', 'ArrowUp wraps to the last option');
    await act(() => typeInto(input, 'acao'));
    assert.deepEqual(
        [...listbox.querySelectorAll('[role="option"]')].map((o) => o.textContent),
        ['Nova ação'],
    );
    assert.equal(dialog.querySelector('[role="status"]').textContent, '1 resultado');
    await act(() => typeInto(input, 'agenda'));
    assert.equal(active().textContent, 'Prazos', 'keywords match');
    await act(() => key(input, 'Enter'));
    assert.deepEqual(picked, ['deadlines']);
    assert.equal(dialog.open, false, 'Enter runs the command and closes');
    await act(() => key(document, 'k', { metaKey: true }));
    assert.equal(dialog.querySelector('[role="combobox"]').value, '', 'the query starts empty again');
    await act(() => typeInto(dialog.querySelector('[role="combobox"]'), 'zzz'));
    assert.match(dialog.textContent, /Nenhum resultado para “zzz”/);
    await act(() => dialog.dispatchEvent(new window.Event('cancel', { cancelable: true })));
    assert.equal(dialog.open, false, 'Escape closes');
});

await test('CommandMenu: records from the server, and Enter does nothing on them while a new answer is on its way', async () => {
    reset();
    const picked = [];
    const line = (id, label, detail) => ({ id, label, detail, onSelect: () => picked.push(id) });
    const groups = [{ id: 'nav', label: 'Navegação', items: [line('cases', 'Processos')] }];
    const found = [{ id: 'found', label: 'Contatos', items: [line('maria', 'Maria Ferreira', 'Pessoa física')] }];
    const menu = (remote) => h(ui.CommandMenu, { groups, remote, open: true, onOpenChange: () => {} });
    const view = await mount(menu({ groups: found, pending: true, problem: null }));
    const input = view.container.querySelector('[role="combobox"]');
    await act(() => typeInto(input, 'ferreira'));
    assert.match(view.container.textContent, /Maria FerreiraPessoa física/, 'not filtered again by the browser');
    await act(() => key(input, 'Enter'));
    assert.deepEqual(picked, [], 'an older record is not opened');
    await view.rerender(menu({ groups: found, pending: false, problem: null }));
    assert.equal(view.container.querySelector('[role="status"]').textContent, '1 resultado');
    await act(() => key(input, 'Enter'));
    assert.deepEqual(picked, ['maria']);
    await view.rerender(menu({ groups: [], pending: true, problem: null }));
    assert.match(view.container.textContent, /Buscando…/);
    await view.rerender(menu({ groups: [], pending: false, problem: 'Não foi possível buscar agora.' }));
    assert.match(view.container.textContent, /Não foi possível buscar agora\./);
});

await test('Table: always solid, labelled scroll region, column scope, sortable header and empty state', async () => {
    reset();
    const sorts = [];
    const table = h(
        ui.Table,
        { caption: 'Processos ativos', stickyHeader: true, surface: 'glass' },
        h(
            ui.TableHead,
            null,
            h(
                'tr',
                null,
                h(ui.TableHeaderCell, { sort: 'ascending', onSort: (next) => sorts.push(next) }, 'Número'),
                h(ui.TableHeaderCell, null, 'Cliente'),
            ),
        ),
        h(ui.TableBody, null, h(ui.TableEmpty, { colSpan: 2 })),
    );
    const view = await mount(table);
    const region = view.container.querySelector('[role="region"]');
    assert.equal(region.getAttribute('aria-label'), 'Processos ativos');
    assert.equal(region.tabIndex, 0, 'keyboard users can scroll it');
    assert.equal(region.getAttribute('data-surface'), 'solid');
    assert.match(region.className, /\bbg-surface\b/);
    assert.equal(view.container.querySelector('[data-glass], .ax-glass'), null, 'never glass, whatever props say');
    assert.equal(view.container.querySelector('caption').textContent, 'Processos ativos');
    const headers = [...view.container.querySelectorAll('th')];
    assert.deepEqual(
        headers.map((th) => th.getAttribute('scope')),
        ['col', 'col'],
    );
    assert.equal(headers[0].getAttribute('aria-sort'), 'ascending');
    assert.equal(headers[1].hasAttribute('aria-sort'), false);
    await act(() => headers[0].querySelector('button').click());
    assert.deepEqual(sorts, ['descending']);
    assert.equal(view.container.querySelector('tbody td').textContent, 'Nenhum registro encontrado.');
    assert.equal(ui.nextSortDirection('none'), 'ascending');
});

function ToastHarness({ api }) {
    Object.assign(api, ui.useToast());
    return null;
}

await test('Toast: polite status vs assertive alert regions, dismiss button, Escape and auto-dismiss', async () => {
    reset();
    const api = {};
    const view = await mount(h(ui.ToastProvider, null, h(ToastHarness, { api })));
    const status = view.container.querySelector('[role="status"]');
    const alert = view.container.querySelector('[role="alert"]');
    assert.equal(status.getAttribute('aria-live'), 'polite');
    assert.equal(alert.getAttribute('aria-live'), 'assertive');
    await act(() => api.notify({ title: 'Prazo salvo', tone: 'success' }));
    await act(() => api.notify({ title: 'Falha ao protocolar', tone: 'danger' }));
    assert.match(status.textContent, /Prazo salvo/);
    assert.match(alert.textContent, /Falha ao protocolar/);
    await act(() => status.querySelector('button[aria-label="Fechar notificação"]').click());
    assert.equal(status.textContent, '');
    await act(() => key(alert.querySelector('[data-tone="danger"]'), 'Escape'));
    assert.equal(alert.textContent, '', 'Escape dismisses the focused toast');
    await act(() => api.notify({ title: 'Rápido', duration: 5 }));
    await act(() => new Promise((resolve) => setTimeout(resolve, 30)));
    assert.equal(status.textContent, '', 'auto-dismissed');
    await act(() => api.notify({ title: 'Erro persistente', tone: 'danger' }));
    await act(() => new Promise((resolve) => setTimeout(resolve, 30)));
    assert.match(alert.textContent, /Erro persistente/, 'errors stay until dismissed');
});

await test('FormField: label, hint and error wired to the control', async () => {
    reset();
    const field = h(
        ui.FormField,
        { label: 'CPF', hint: 'Somente números', error: 'CPF inválido', required: true },
        h(ui.Input, { name: 'cpf' }),
    );
    const view = await mount(field);
    const input = view.container.querySelector('input');
    const label = view.container.querySelector('label');
    assert.equal(label.htmlFor, input.id);
    assert.equal(input.getAttribute('aria-invalid'), 'true');
    assert.equal(input.required, true);
    const described = input
        .getAttribute('aria-describedby')
        .split(' ')
        .map((id) => document.getElementById(id).textContent);
    assert.deepEqual(described, ['CPF inválido', 'Somente números']);
    const select = await mount(
        h(
            ui.FormField,
            { label: 'Área' },
            h(ui.Select, { placeholder: 'Selecione…', options: [{ value: 'civel', label: 'Cível' }] }),
        ),
    );
    const control = select.container.querySelector('select');
    assert.equal(select.container.querySelector('label').htmlFor, control.id);
    assert.equal(control.hasAttribute('aria-invalid'), false);
});

await test('Popover: aria-expanded, Escape returns focus, outside click closes', async () => {
    reset();
    const view = await mount(
        h(
            'div',
            null,
            h(ui.Popover, { label: 'Filtros', trigger: h('button', null, 'Filtros') }, h('button', null, 'Aplicar')),
            h('p', { id: 'outside' }, 'fora'),
        ),
    );
    const trigger = view.container.querySelector('button');
    assert.equal(trigger.getAttribute('aria-expanded'), 'false');
    await act(() => trigger.click());
    const panel = document.getElementById(trigger.getAttribute('aria-controls'));
    assert.equal(trigger.getAttribute('aria-expanded'), 'true');
    assert.equal(panel.getAttribute('role'), 'dialog');
    assert.equal(panel.getAttribute('aria-label'), 'Filtros');
    assert.equal(document.activeElement.textContent, 'Aplicar', 'focus moves into the panel');
    const escape = new window.KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true });
    await act(() => document.activeElement.dispatchEvent(escape));
    assert.equal(escape.defaultPrevented, true, 'a dialog around it stays open');
    assert.equal(trigger.getAttribute('aria-expanded'), 'false');
    assert.equal(document.activeElement, trigger);
    await act(() => trigger.click());
    await act(() =>
        document.getElementById('outside').dispatchEvent(new window.PointerEvent('pointerdown', { bubbles: true })),
    );
    assert.equal(trigger.getAttribute('aria-expanded'), 'false');
});

/** jsdom has no layout and no `popover`: a 300 px window, and a panel of 256 x 100 px. */
function fakeLayout(anchor) {
    const { prototype } = window.HTMLElement;
    const size = { width: 256, height: 100 };
    const root = document.documentElement;
    const layout = [
        [prototype, 'showPopover', { value: () => {} }],
        [prototype, 'offsetWidth', { get: () => size.width }],
        [prototype, 'offsetHeight', { get: () => size.height }],
        [prototype, 'getBoundingClientRect', { value: () => anchor }],
        [root, 'clientWidth', { value: 300 }],
        [root, 'clientHeight', { value: 300 }],
    ].map(([target, name, how]) => {
        const before = Object.getOwnPropertyDescriptor(target, name);
        Object.defineProperty(target, name, Object.assign(how, { configurable: true }));
        return () => (before ? Object.defineProperty(target, name, before) : delete target[name]);
    });
    return { size, restore: () => layout.forEach((undo) => undo()) };
}

await test('Popover: a floating panel stays inside the window, also after a scroll while it still grows', async () => {
    reset();
    for (const [anchor, left, top] of [
        [{ left: 250, top: 20, bottom: 40 }, '36px', '48px'],
        [{ left: 10, top: 250, bottom: 270 }, '10px', '142px'],
    ]) {
        const { size, restore } = fakeLayout(anchor);
        const view = await mount(
            h(ui.Popover, { label: 'Ajuda', floating: true, trigger: h('button', null, '?') }, 'a'),
        );
        await act(() => view.container.querySelector('button').click());
        const { style } = view.container.querySelector('[role="dialog"]');
        assert.deepEqual([style.left, style.top], [left, top]);
        size.width = 34;
        window.dispatchEvent(new window.Event('scroll'));
        assert.deepEqual([style.left, style.top], [left, top]);
        await view.unmount();
        restore();
    }
});

await test('Button: type=button by default and an announced, inert loading state', async () => {
    reset();
    let clicks = 0;
    const view = await mount(h(ui.Button, { loading: true, onClick: () => clicks++ }, 'Salvar'));
    const button = view.container.querySelector('button');
    assert.equal(button.type, 'button');
    assert.equal(button.getAttribute('aria-busy'), 'true');
    assert.match(button.textContent, /Carregando/);
    await act(() => button.click());
    assert.equal(clicks, 0);
});

await test('Card glass is opt-in; Badge tones are labelled by text', async () => {
    reset();
    const view = await mount(
        h(
            'div',
            null,
            h(ui.Card, null, 'Conteúdo'),
            h(ui.Card, { surface: 'glass' }, 'KPI'),
            h(ui.Badge, { tone: 'danger', dot: true }, 'Atrasado'),
        ),
    );
    const [solid, glassCard] = view.container.firstChild.children;
    assert.equal(solid.getAttribute('data-surface'), 'solid');
    assert.equal(solid.hasAttribute('data-glass'), false);
    assert.equal(glassCard.getAttribute('data-glass'), 'frosted');
    const badge = view.container.querySelector('[data-tone="danger"]');
    assert.equal(badge.textContent, 'Atrasado');
    assert.equal(badge.querySelector('[aria-hidden="true"]') !== null, true);
});

await test('isApplePlatform / commandShortcut: ⌘K on macOS, iOS and iPadOS, Ctrl+K elsewhere', () => {
    const apple = [
        { userAgentData: { platform: 'macOS' } },
        { platform: 'MacIntel' },
        { platform: 'iPhone' },
        { platform: '', userAgent: 'Mozilla/5.0 (iPad; CPU OS 17_0 like Mac OS X)' },
    ];
    const other = [
        { userAgentData: { platform: 'Windows' } },
        { platform: 'Win32' },
        { platform: 'Linux x86_64' },
        { userAgent: 'Mozilla/5.0 (X11; Linux x86_64)' },
        {},
    ];
    for (const nav of apple) assert.equal(ui.isApplePlatform(nav), true, JSON.stringify(nav));
    for (const nav of other) assert.equal(ui.isApplePlatform(nav), false, JSON.stringify(nav));
    assert.equal(ui.isApplePlatform(undefined), false, 'no navigator (SSR) is non-Apple');
    // userAgentData wins over a legacy platform string.
    assert.equal(ui.isApplePlatform({ userAgentData: { platform: 'Windows' }, platform: 'MacIntel' }), false);
    assert.deepEqual(ui.commandShortcut(true), { label: ['⌘', 'K'], aria: 'Meta+K' });
    assert.deepEqual(ui.commandShortcut(false), { label: ['Ctrl', 'K'], aria: 'Control+K' });
});

await test('useCommandShortcut reads the live navigator after mount (stubbed platform)', async () => {
    const original = Object.getOwnPropertyDescriptor(globalThis, 'navigator');
    const Probe = () => h('p', { 'data-probe': '' }, ui.useCommandShortcut().label.join('+'));
    try {
        for (const [platform, expected] of [
            ['MacIntel', '⌘+K'],
            ['Win32', 'Ctrl+K'],
        ]) {
            reset();
            Object.defineProperty(globalThis, 'navigator', { value: { platform }, configurable: true });
            const view = await mount(h(Probe));
            assert.equal(view.container.querySelector('[data-probe]').textContent, expected, platform);
        }
    } finally {
        if (original) Object.defineProperty(globalThis, 'navigator', original);
    }
});
