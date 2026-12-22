// Content that changes in place (#405): what the user sees turn, fold and come in, and that nothing is left behind.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { flush, installMovingDom } from './support/moving-dom.mjs';

installMovingDom();
const { soften } = await bundle('resources/js/components/motion/soften.ts', 'ui-changes-soften');
const { enliven } = await bundle('resources/js/components/motion/rows.ts', 'ui-changes-rows');

const byId = (id) => document.getElementById(id);
const targets = (film) => film.running.map(({ target }) => target.id).filter(Boolean);

/* `hidden="hidden"`: the test DOM reports an empty old value as no value at all. */
const SCREEN = `<div><header><h1>Processos</h1><p id="total">12 casos</p></header>
    <div id="column"><section id="first"><p id="name">Ação de cobrança</p><p id="due">Vence amanhã</p></section>
    <section id="second"><div id="panel-a"><p>Juros</p></div><div id="panel-b" hidden="hidden"></div></section></div></div>`;

/** A screen that stays while its data changes. Texts and counts, not nodes: a failing comparison would print them all. */
function liveScreen(options) {
    const film = installMovingDom(options);
    window.Element.prototype.getAnimations = () => [];
    document.body.innerHTML = `<main>${SCREEN}</main>`;
    const main = document.querySelector('main');
    soften(main);
    const change = async (edit) => {
        film.running.length = 0;
        edit();
        await flush();
    };
    return {
        film,
        change,
        echoes: () => Array.from(main.querySelectorAll('.ax-echo-layer > *'), (copy) => copy.textContent.trim()),
        copies: () => main.querySelectorAll('[inert]').length,
    };
}

await test('words: the old ones stay in sight over the new ones, for the eye only, and go', async () => {
    const { film, change, echoes, copies } = liveScreen();
    await change(() => (byId('total').firstChild.data = '3 casos'));
    assert.equal(byId('total').textContent, '3 casos', 'the page is in its final state at once');
    assert.deepEqual(echoes(), ['12 casos']);
    const layer = document.querySelector('.ax-echo-layer');
    assert.deepEqual(
        [layer.inert, layer.getAttribute('aria-hidden'), layer.querySelectorAll('[id]').length],
        [true, 'true', 0],
    );
    await film.finish();
    assert.equal(copies(), 0);
});

await test('a part that leaves folds away where it stood', async () => {
    const { film, change, copies } = liveScreen();
    await change(() => byId('name').remove());
    const parts = Array.from(byId('first').children, (part) => [part.textContent, part.hasAttribute('inert')]);
    assert.deepEqual(parts, [
        ['Ação de cobrança', true],
        ['Vence amanhã', false],
    ]);
    await film.finish();
    assert.equal(copies(), 0);
});

await test('a part that takes the place of another turns out of it', async () => {
    const { film, change, echoes, copies } = liveScreen();
    const form = Object.assign(document.createElement('form'), { id: 'form', textContent: 'Registrar pagamento' });
    await change(() => byId('name').replaceWith(form));
    assert.deepEqual(echoes(), ['Ação de cobrança']);
    assert.equal(byId('first').childElementCount, 2, 'the old part takes no room beside the new one');
    assert.deepEqual([...new Set(targets(film))], ['form']);
    await film.finish();
    assert.equal(copies(), 0);
});

await test('panels shown in turn: one becomes the next, also when the page empties the old one at once', async () => {
    const { film, change, echoes, copies } = liveScreen();
    await change(() => {
        byId('panel-a').hidden = true;
        byId('panel-a').replaceChildren();
        byId('panel-b').append(Object.assign(document.createElement('p'), { id: 'inside', textContent: 'Parcelas' }));
        byId('panel-b').hidden = false;
    });
    assert.deepEqual(echoes(), ['Juros']);
    assert.deepEqual([...new Set(targets(film))], ['panel-b'], 'what is inside comes with its panel');
    await film.finish();
    assert.equal(copies(), 0);
});

await test('reduced motion: what changed is simply there', async () => {
    const { film, change, copies } = liveScreen({ reduced: true });
    await change(() => {
        byId('total').firstChild.data = '3 casos';
        byId('name').remove();
    });
    assert.deepEqual([film.running.length, copies()], [0, 0]);
});

/** Rows of 40 px; with fewer rows the first column needs less room, so the second one starts further to the left. */
function installTableLayout() {
    const offset = (get) => ({ get, configurable: true });
    const rowsIn = (element) => element.querySelectorAll('tbody > tr:not([inert], [inert] tr)').length;
    const second = () => (rowsIn(document.body) > 1 ? 200 : 120);
    Object.defineProperties(window.HTMLElement.prototype, {
        offsetHeight: offset(function height() {
            return this.tagName === 'TR' ? 40 : rowsIn(this) * 40;
        }),
        offsetLeft: offset(function left() {
            return this.matches('th:nth-child(2), td:nth-child(2)') ? second() : 0;
        }),
        offsetTop: offset(() => 0),
        offsetParent: offset(() => document.body),
    });
}

await test('a filtered table: its box closes with the rows, which leave inside it, and its columns slide', async () => {
    const film = installMovingDom();
    window.Element.prototype.getAnimations = () => [];
    installTableLayout();
    const row = (id) => `<tr id="${id}"><td>${id}</td><td>Ativo</td></tr>`;
    document.body.innerHTML = `<div id="box"><table><thead><tr id="headings"><th>Caso</th><th id="status">Situação</th></tr></thead>
        <tbody id="rows">${['a', 'b', 'c'].map(row).join('')}</tbody></table></div>`;
    enliven(byId('rows'));
    byId('a').remove();
    byId('c').remove();
    await flush();
    const box = film.running.find(({ target }) => target.id === 'box');
    assert.deepEqual(
        box.frames.map(({ height, overflowY }) => [height, overflowY]),
        [
            ['120px', 'clip'],
            ['40px', 'clip'],
        ],
    );
    assert.equal(byId('box').querySelectorAll('.ax-echo-layer > table').length, 2, 'cut by the box as it closes');
    const heading = film.running.find(({ target }) => target.id === 'status');
    assert.equal(heading.frames[0].transform, 'translateX(80px)');
    await film.finish();
    assert.equal(document.querySelectorAll('[inert]').length, 0);
});
