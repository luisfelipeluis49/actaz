// The case list (#395): the panel at its side (open, walk, close, focus) and the choice "Todos / Meus".
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { act, installDom, key, mount } from './support/dom.mjs';
import { setPage } from './support/inertia-stub.mjs';

installDom();
const React = await import('react');
const alias = { '@inertiajs/react': 'tests/support/inertia-stub.mjs' };
const { default: CaseIndex } = await bundle('resources/js/pages/Erp/Law/Cases/Index.tsx', 'ui-case-list', alias);
const { daysAgoBR, daysBetween, shortAreaName } = await bundle('resources/js/i18n/cases.ts', 'ui-case-list-i18n');

const NO_FILTERS = {
    q: '',
    status: null,
    case_type: null,
    practice_area: null,
    client_polo: null,
    responsible_user_id: null,
};

const row = (id, extra = {}) => ({
    id,
    title: `Caso ${id}`,
    case_type: 'judicial',
    case_number: `000000${id}-00.2026.8.26.0100`,
    subject: null,
    is_sealed: false,
    status: 'active',
    practice_area: 'civil',
    client_polo: 'ativo',
    court: 'TJSP',
    client_name: `Cliente ${id}`,
    responsible_name: 'Ana Souza',
    updated_at: '2026-12-19T10:00:00Z',
    ...extra,
});

const pageProps = (rows, filters = {}) => ({
    firm: { id: 1, name: 'Escritório Teste' },
    cases: { data: rows, links: [], total: rows.length },
    filters: { ...NO_FILTERS, ...filters },
    members: [
        { id: 7, name: 'Ana Souza' },
        { id: 8, name: 'Bruno Lima' },
    ],
    practice_areas: [{ value: 'civil', label: 'Direito Civil' }],
    client_polos: ['ativo', 'passivo', 'terceiro'],
    can_manage: true,
});

async function open(rows, { filters, user = { id: 7, name: 'Ana Souza', email: 'ana@escritorio.test' } } = {}) {
    installDom();
    const props = pageProps(rows, filters);
    const auth = { user, permissions: [] };
    setPage({ url: '/erp/juridico/processos', props: { auth, errors: {}, ...props } });
    const view = await mount(React.createElement(CaseIndex, props));
    return {
        rerender: (next, nextFilters) => view.rerender(React.createElement(CaseIndex, pageProps(next, nextFilters))),
    };
}

const panel = () => document.querySelector('aside[aria-labelledby="case-preview-title"]');
const name = () => panel()?.querySelector('h2')?.textContent ?? null;
const peek = (id) => document.querySelector(`[data-peek="${id}"]`);
const press = (value, init) => act(() => key(document.activeElement, value, init));
const calls = () => globalThis.__INERTIA_CALLS__;

await test('peek: opens beside the list with the focus on the name of the case', async () => {
    await open([row(1), row(2)]);
    assert.equal(name(), null);
    await act(() => peek(2).click());
    assert.equal(name(), 'Caso 2');
    assert.equal(document.activeElement.id, 'case-preview-title');
    assert.deepEqual(
        [peek(1), peek(2)].map((button) => button.getAttribute('aria-pressed')),
        ['false', 'true'],
    );
});

await test('peek: up and down walk the rows and the panel stays, with other words', async () => {
    await open([row(1), row(2, { client_name: null }), row(3)]);
    await act(() => peek(1).click());
    const [aside, title] = [panel(), panel().querySelector('h2')];
    await press('ArrowDown');
    assert.equal(name(), 'Caso 2');
    assert.match(panel().textContent, /Não informado: cliente/);
    assert.ok(panel() === aside && panel().querySelector('h2') === title, 'the same panel');
    assert.equal(document.activeElement.id, 'case-preview-title');
    await press('ArrowDown');
    await press('ArrowDown');
    assert.equal(name(), 'Caso 3', 'stops at the last row');
    await press('ArrowUp', { ctrlKey: true });
    assert.equal(name(), 'Caso 3', 'a shortcut of the browser is left alone');
    await press('ArrowUp');
    assert.equal(name(), 'Caso 2');
});

await test('peek: with the focus on a row, walking takes it to the button of the next one', async () => {
    await open([row(1), row(2)]);
    await act(() => peek(1).click());
    await act(() => peek(1).focus());
    await press('ArrowDown');
    assert.equal(document.activeElement.dataset.peek, '2');
});

await test('peek: Escape closes it and gives the focus to the row on show', async () => {
    await open([row(1), row(2)]);
    await act(() => peek(1).click());
    await press('ArrowDown');
    await press('Escape');
    assert.equal(name(), null);
    assert.equal(document.activeElement.dataset.peek, '2');
    await press('ArrowUp');
    assert.equal(name(), null, 'the keys only walk while the panel is open');
});

await test('peek: the button of the row on show and the "×" close it too', async () => {
    await open([row(1), row(2)]);
    await act(() => peek(1).click());
    await act(() => peek(1).click());
    assert.equal(name(), null);
    await act(() => peek(2).click());
    await act(() => panel().querySelector('button[aria-label="Fechar resumo"]').click());
    assert.equal(name(), null);
    assert.equal(document.activeElement.dataset.peek, '2');
});

await test('peek: goes with a row that a filter took away and does not come back by itself', async () => {
    const { rerender } = await open([row(1), row(2)]);
    await act(() => peek(1).click());
    await rerender([row(2)], { status: 'active' });
    assert.equal(name(), null);
    await rerender([row(1), row(2)]);
    assert.equal(name(), null);
});

await test('peek: a sealed case shows only what its row has, asks the server nothing and is not prefetched', async () => {
    await open([row(1, { is_sealed: true })]);
    const requests = [];
    globalThis.fetch = (url) => requests.push(url);
    await act(() => peek(1).click());
    assert.match(panel().textContent, /Segredo de justiça/);
    assert.equal(calls().length + requests.length, 0);
    // Any GET of the dossier is written in the access log, so a link must never load it before the click.
    const links = [...document.querySelectorAll('a[href="/erp/juridico/cases/1"]')];
    assert.equal(links.length, 2);
    assert.equal(links.filter((link) => link.hasAttribute('prefetch')).length, 0);
});

await test('"Meus" is the filter by the signed-in person, and the other filters stay', async () => {
    await open([row(1)], { filters: { status: 'active' } });
    const group = document.querySelector('[role="group"][aria-label="Casos de quem"]');
    const pressed = () =>
        [...group.querySelectorAll('button')].map((b) => [
            b.textContent,
            b.ariaPressed ?? b.getAttribute('aria-pressed'),
        ]);
    assert.deepEqual(pressed(), [
        ['Todos', 'true'],
        ['Meus', 'false'],
    ]);
    await act(() => group.querySelectorAll('button')[1].click());
    assert.deepEqual(calls().at(-1), [
        'get',
        '/erp/juridico/processos',
        { status: 'active', responsible_user_id: '7' },
    ]);
    assert.deepEqual(pressed(), [
        ['Todos', 'false'],
        ['Meus', 'true'],
    ]);
    assert.equal(document.querySelector('select[name="responsible_user_id"]').value, '7');
});

await test('"Todos / Meus": neither is current for a colleague, and people outside the firm do not get it', async () => {
    await open([row(1)], { filters: { responsible_user_id: 8 } });
    assert.equal(document.querySelectorAll('[aria-label="Casos de quem"] [aria-pressed="true"]').length, 0);
    await open([row(1)], { user: { id: 99, name: 'Visita' } });
    assert.equal(document.querySelectorAll('[aria-label="Casos de quem"]').length, 0);
});

await test('the summary says "encontrados" only when something is filtered', async () => {
    const summary = () => document.querySelector('header [role="status"]').textContent;
    await open([row(1), row(2)], { filters: { page: 1 } });
    assert.equal(summary(), '2 casos');
    await open([row(1)], { filters: { q: 'caso' } });
    assert.equal(summary(), '1 caso encontrado');
});

await test('a list without results offers the way back to every case', async () => {
    await open([], { filters: { status: 'closed' } });
    const clear = [...document.querySelectorAll('button')].find((button) => button.textContent === 'Limpar filtros');
    await act(() => clear.click());
    assert.deepEqual(calls().at(-1), ['get', '/erp/juridico/processos', {}]);
});

await test('short dates count calendar days in São Paulo', () => {
    // 01:30 UTC of the 21st is still the evening of the 20th in São Paulo.
    const now = new Date('2026-12-21T12:00:00Z');
    assert.equal(daysAgoBR('2026-12-21T03:30:00Z', now), 'hoje');
    assert.equal(daysAgoBR('2026-12-21T01:30:00Z', now), 'ontem');
    assert.equal(daysAgoBR('2026-12-18T12:00:00Z', now), 'há 3 dias');
    assert.equal(daysAgoBR('2026-11-21T12:00:00Z', now), 'há 30 dias');
    assert.equal(daysAgoBR('2026-11-20T12:00:00Z', now), '20/11/2026');
    assert.equal(daysAgoBR('2026-12-22T12:00:00Z', now), 'hoje', 'a clock ahead of ours');
    assert.equal(daysBetween('2026-12-21', '2026-12-24'), 3);
    assert.equal(daysBetween('2026-12-21', '2026-12-20'), -1);
});

await test('the area loses the word its column already says', () => {
    assert.equal(shortAreaName('Direito do Consumidor'), 'Consumidor');
    assert.equal(shortAreaName('Direito Imobiliário'), 'Imobiliário');
    assert.equal(shortAreaName('Recuperação Judicial e Falência'), 'Recuperação Judicial e Falência');
});

await test('a number that cannot be read is not called missing, in the list and in the panel (#519)', async () => {
    const lost = 'Texto ilegível: fale com o suporte';
    await open([row(1, { title: lost, case_number: null, has_unreadable_text: true }), row(2, { case_number: null })]);
    const line = (id) => peek(id).closest('tr').textContent;
    assert.match(line(1), /Número CNJ ilegível/);
    assert.doesNotMatch(line(1), /Sem número CNJ/);
    assert.match(line(2), /Sem número CNJ/);
    await act(() => peek(1).click());
    assert.match(panel().textContent, /Número CNJ ilegível/);
});
