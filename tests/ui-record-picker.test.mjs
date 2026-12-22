// The field that finds a case or a contact and keeps its id (#395): search, keyboard, clearing, fallback.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { act, installDom, key, mount } from './support/dom.mjs';

const STUB = { '@inertiajs/react': 'tests/support/inertia-stub.mjs' };

installDom();
const React = await import('react');
const h = React.createElement;

const PEOPLE = [
    { id: 7, label: 'Marília Conceição Prado', detail: 'marilia@exemplo.com.br' },
    { id: 9, label: 'Mário Prado', detail: null },
];
const CASES = [{ id: 31, label: 'Prado × Banco Alfa', detail: '0004520-42.2024.8.26.9999', is_sealed: true }];

const pause = (ms) => act(() => new Promise((resolve) => setTimeout(resolve, ms)));
const json = (body, status = 200) => ({
    status,
    ok: status < 400,
    headers: new Map([['content-type', 'application/json']]),
    json: async () => body,
});

let asked = [];
/** `answer(path, q)` stands for the server. Each test starts from a page that has asked nothing yet. */
async function start(answer = (path) => json({ options: path.endsWith('contatos') ? PEOPLE : CASES })) {
    installDom();
    asked = [];
    globalThis.fetch = async (url) => {
        const { pathname, searchParams } = new URL(url, 'https://actaz.test');
        asked.push([pathname, searchParams.get('q')]);
        return answer(pathname, searchParams.get('q'));
    };
    return bundle('resources/js/components/ui/index.ts', 'ui-record-picker', STUB);
}

function change(element, value) {
    Object.getOwnPropertyDescriptor(window.HTMLInputElement.prototype, 'value').set.call(element, value);
    element.dispatchEvent(new window.Event('input', { bubbles: true }));
}

/** A form with one picker, as the screens use it. */
function form(ui, { kind = 'contact', first = '', initial = null, chosen = [] } = {}) {
    return function Form() {
        const [value, setValue] = React.useState(first);
        const onChange = (id, record) => {
            chosen.push([id, record?.label ?? null]);
            setValue(id);
        };
        const label = ui.useRecordLabel(kind, 'Contato');
        return h(
            'div',
            null,
            h(ui.FormField, { label }, h(ui.RecordPicker, { kind, name: 'record_id', value, onChange, initial })),
            h('button', { type: 'button', onClick: () => setValue('') }, 'Recomeçar'),
        );
    };
}

async function mountForm(ui, options) {
    const { container } = await mount(h(form(ui, options)));
    await pause(5);
    return {
        container,
        field: () => container.querySelector('input:not([type="hidden"])'),
        id: () => container.querySelector('[name="record_id"]').value,
        options: () => [...container.querySelectorAll('[role="option"]')],
        said: () => container.querySelector('[role="status"]').textContent,
    };
}

await test('record picker: searches when the typing pauses, and Enter keeps the id of the first result', async () => {
    const ui = await start();
    const chosen = [];
    const page = await mountForm(ui, { chosen });
    assert.deepEqual(asked, [['/erp/opcoes/contatos', '']], 'the recent ones are asked for once, before anyone types');
    for (const text of ['m', 'ma', 'mar']) await act(() => change(page.field(), text));
    assert.equal(asked.filter(([, q]) => q).length, 0, 'no request per letter');
    assert.equal(page.options().length, 0, 'the list waits for its answer, so it opens once');
    await act(() => key(page.field(), 'Enter'));
    assert.deepEqual(chosen, [], 'Enter never takes a result of an older text');
    await pause(300);
    assert.deepEqual(asked.at(-1), ['/erp/opcoes/contatos', 'mar']);
    assert.deepEqual(
        page.options().map((option) => option.querySelector('b')?.textContent),
        ['Mar', 'Már'],
        'the typed part is bold, with or without accents',
    );
    assert.equal(page.said(), '2 resultados');
    assert.equal(page.field().getAttribute('aria-activedescendant'), page.options()[0].id);
    await act(() => key(page.field(), 'ArrowDown'));
    assert.equal(page.options()[1].getAttribute('aria-selected'), 'true');
    await act(() => key(page.field(), 'Enter'));
    assert.deepEqual(chosen, [['9', 'Mário Prado']]);
    assert.equal(page.id(), '9');
    assert.equal(page.field().value, 'Mário Prado');
    assert.equal(page.field().getAttribute('aria-expanded'), 'false');
});

await test('record picker: opens on a click or Tab, not because a dialog focused it', async () => {
    const ui = await start();
    const page = await mountForm(ui);
    await act(() => page.field().focus());
    assert.equal(page.options().length, 0);
    await act(() => page.field().dispatchEvent(new window.KeyboardEvent('keyup', { key: 'Tab', bubbles: true })));
    assert.equal(page.options().length, 2, 'the recent ones');
    assert.match(page.container.textContent, /Recentes/);
    await act(() => page.options()[0].click());
    assert.equal(page.id(), '7');
});

await test('record picker: Escape and leaving the field give the chosen name back, and only close the list', async () => {
    const ui = await start();
    const initial = { id: 31, label: 'Prado × Banco Alfa', detail: null, is_sealed: true };
    const page = await mountForm(ui, { kind: 'case', first: '31', initial });
    assert.equal(page.field().value, 'Prado × Banco Alfa');
    let reached = 0;
    document.addEventListener('keydown', () => (reached += 1));
    await act(() => change(page.field(), 'outro'));
    const escape = new window.KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true });
    await act(() => page.field().dispatchEvent(escape));
    assert.equal(escape.defaultPrevented, true, 'the dialog around it stays open');
    assert.equal(reached, 0);
    assert.equal(page.field().value, 'Prado × Banco Alfa');
    await act(() => page.field().focus());
    await act(() => change(page.field(), 'mais um'));
    await act(() => page.field().blur());
    assert.equal(page.field().value, 'Prado × Banco Alfa');
    assert.equal(page.id(), '31');
});

await test('record picker: the "×" empties it and keeps the focus; so does a form that starts over', async () => {
    const ui = await start();
    const page = await mountForm(ui, { first: '7', initial: PEOPLE[0] });
    await act(() => page.container.querySelector('button[aria-label="Limpar contato"]').click());
    assert.equal(page.id(), '');
    assert.equal(page.field().value, '');
    assert.equal(document.activeElement === page.field(), true);
    assert.equal(page.options().length, 0, 'nothing opens by itself');
    await act(() => page.field().click());
    await act(() => page.options()[1].click());
    assert.equal(page.field().value, 'Mário Prado');
    await act(() => [...page.container.querySelectorAll('button')].at(-1).click());
    assert.equal(page.field().value, '');
});

await test('record picker: says when there is no access or no result', async () => {
    const ui = await start((path, q) => (q ? json({ options: [] }) : json({}, 403)));
    const page = await mountForm(ui);
    await act(() => page.field().click());
    await pause(5);
    assert.equal(page.said(), 'Sem acesso a esta busca.');
    assert.equal(page.field().getAttribute('aria-expanded'), 'false', 'there is no list to point to');
    await act(() => change(page.field(), 'zzz'));
    await pause(300);
    assert.equal(page.said(), 'Nenhum contato encontrado.');
});

await test('record picker: without a search on the server the number is typed, as before', async () => {
    const ui = await start(() => json({}, 404));
    const page = await mountForm(ui);
    assert.equal(page.field().type, 'number');
    assert.equal(page.field().name, 'record_id');
    assert.equal(page.container.querySelector('label').textContent, 'Contato (ID)');
    await act(() => change(page.field(), '12'));
    assert.equal(page.id(), '12');
});

await test('record picker: is one part of a filter bar when it has a label', async () => {
    const ui = await start();
    globalThis.__INERTIA_CALLS__ = [];
    function Bar() {
        const filters = ui.useFilters('/erp/lista', { contact_id: null });
        const onChange = (id) => filters.set('contact_id', id);
        const value = filters.values.contact_id;
        const picker = h(ui.RecordPicker, { kind: 'contact', name: 'contact_id', label: 'Contato', value, onChange });
        return h(ui.FilterBar, { label: 'Filtrar', filters }, h(ui.FilterGroup, null, picker));
    }
    const { container } = await mount(h(Bar));
    await pause(5);
    const field = container.querySelector('input[role="combobox"][aria-label="Contato"]');
    await act(() => field.click());
    await act(() => container.querySelectorAll('[role="option"]')[0].click());
    assert.deepEqual(globalThis.__INERTIA_CALLS__, [['get', '/erp/lista', { contact_id: '7' }]]);
    assert.equal(field.value, 'Marília Conceição Prado');
    await act(() => container.querySelector('button[aria-label="Limpar filtros"]').click());
    assert.equal(field.value, '');
});
