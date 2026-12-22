// Movement kit (#391): what the user sees move, and what assistive technology and focus get meanwhile.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { act, installDom, mount } from './support/dom.mjs';

installDom();
const React = await import('react');
const motion = await bundle('resources/js/components/motion/index.ts', 'ui-motion');
const { visitOptions } = await bundle('resources/js/components/motion/pageTurn.ts', 'ui-motion-page');
const { soften } = await bundle('resources/js/components/motion/soften.ts', 'ui-motion-soften');
const ui = await bundle('resources/js/components/ui/index.ts', 'ui-motion-ui');
const h = React.createElement;

/** Ids, not nodes: a failing comparison would print the whole document. */
const focused = () => document.activeElement?.id;
const flush = () => act(() => new Promise((resolve) => setTimeout(resolve, 0)));

/** A page that can animate: boxes have a size and every animation waits for `finish`. */
function installMovingDom({ reduced = false } = {}) {
    const window = installDom({ media: { '(prefers-reduced-motion: reduce)': reduced } });
    const running = [];
    window.document.getAnimations = () => [];
    window.HTMLElement.prototype.getBoundingClientRect = () => ({
        left: 10,
        top: 10,
        right: 110,
        bottom: 50,
        width: 100,
        height: 40,
        x: 10,
        y: 10,
    });
    Object.defineProperty(window.HTMLElement.prototype, 'offsetHeight', { get: () => 40, configurable: true });
    Object.defineProperty(window.HTMLElement.prototype, 'offsetWidth', { get: () => 100, configurable: true });
    window.Element.prototype.animate = function animate(frames, options) {
        let end;
        const finished = new Promise((resolve) => (end = resolve));
        const animation = { target: this, frames, options, finished, cancelled: false };
        animation.cancel = () => ((animation.cancelled = true), end());
        animation.finish = end;
        running.push(animation);
        return animation;
    };
    return { running, finish: () => (running.splice(0).forEach((a) => a.finish()), flush()) };
}

await test('tempo: springs run from 0 to 1, and the CSS copy of the tempo is the same', () => {
    for (const { duration, easing } of Object.values(motion.TEMPO)) {
        const points = easing.slice('linear('.length, -1).split(', ').map(Number);
        assert.equal(points[0], 0);
        assert.equal(points.at(-1), 1);
        assert.ok(Math.max(...points) < 1.05, 'a hint of overshoot at most');
        assert.ok(duration < 600, 'never keeps the user waiting');
    }
    const css = readFileSync('resources/css/app.css', 'utf8');
    assert.ok(css.includes(`--ax-duration-move: ${motion.TEMPO.move.duration}ms;`));
    const token = css.match(/--ax-ease-move:\s*linear\(([^)]*)\)/)[1];
    const points = (list) => list.split(',').map((value) => Number(value));
    assert.deepEqual(points(token), points(motion.TEMPO.move.easing.slice('linear('.length, -1)));
});

function Opener({ kit, remount = false }) {
    const [open, setOpen] = React.useState(false);
    const dialog = h(
        kit.Dialog,
        { open, onClose: () => setOpen(false), title: 'Nova tarefa' },
        h('input', { id: 'titulo' }),
    );
    return h(
        'div',
        null,
        h('button', { id: 'opener', onClick: () => setOpen(true) }, 'Nova tarefa'),
        (!remount || open) && dialog,
    );
}

/** For each time the focus moved during `change`: did it go to something marked as gone, and so invisible? */
async function focusWhileHidden(change) {
    const hidden = [];
    const note = ({ target }) => hidden.push(target.closest('[data-leaving]') !== null);
    document.addEventListener('focusin', note);
    await act(change);
    document.removeEventListener('focusin', note);
    return hidden;
}

for (const remount of [false, true]) {
    await test(`dialog ${remount ? 'mounted open' : 'always mounted'}: folds back into its button and leaves nothing behind`, async () => {
        const film = installMovingDom();
        /* Loaded for this page: the kit listens to presses on the document it starts with. */
        const kit = await import(`../node_modules/.cache/ui-tests/ui-motion-ui/index.mjs?remount=${remount}`);
        const view = await mount(h(Opener, { kit, remount }));
        const opener = view.container.querySelector('#opener');
        opener.focus();
        await act(() => opener.click());
        const veil = film.running.find((animation) => animation.target === opener);
        assert.ok(veil, 'the button has become the dialog');
        await act(() =>
            view.container.querySelector('dialog').dispatchEvent(new window.Event('cancel', { cancelable: true })),
        );
        const layer = document.querySelector('.ax-exit-layer');
        assert.ok(layer, 'a copy folds back');
        assert.equal(layer.inert, true);
        assert.equal(layer.getAttribute('aria-hidden'), 'true');
        assert.equal(
            layer.querySelectorAll('[id], [name], [role]').length,
            0,
            'the copy never counts as the real form',
        );
        assert.equal(focused(), 'opener', 'focus is back before the movement ends');
        await film.finish();
        assert.equal(document.querySelectorAll('.ax-exit-layer, .ax-ghost').length, 0);
        assert.equal(veil.cancelled, true, 'the button is visible again');
        assert.deepEqual(await focusWhileHidden(() => opener.click()), [false], 'opened again, it takes the focus');
        await view.unmount();
    });
}

await test('reduced motion: everything is in its final state at once', async () => {
    const film = installMovingDom({ reduced: true });
    const view = await mount(h(Opener, { kit: ui }));
    await act(() => view.container.querySelector('#opener').click());
    await act(() =>
        view.container.querySelector('dialog').dispatchEvent(new window.Event('cancel', { cancelable: true })),
    );
    assert.equal(document.querySelectorAll('.ax-exit-layer').length, 0);
    assert.equal(film.running.length, 0);
    await view.unmount();
});

await test('Unfold: a button becomes its form in place, takes the focus and gives it back', async () => {
    installDom();
    const element = h(motion.Unfold, {
        label: 'Registrar pagamento',
        trigger: (props) => h('button', { id: 'pay', type: 'button', ...props }, 'Registrar pagamento'),
        children: (close) =>
            h(
                'form',
                null,
                h('input', { id: 'valor' }),
                h('button', { id: 'cancel', type: 'button', onClick: close }, 'Cancelar'),
            ),
    });
    const view = await mount(element);
    const find = (selector) => view.container.querySelector(selector);
    assert.equal(find('#pay').getAttribute('aria-expanded'), 'false');
    await act(() => find('#pay').click());
    assert.equal(Boolean(find('#pay')), false, 'the button is the form now');
    assert.equal(find('[role="group"]').getAttribute('aria-label'), 'Registrar pagamento');
    assert.equal(focused(), 'valor');
    await act(() => find('#cancel').click());
    assert.equal(Boolean(find('#valor')), false);
    assert.equal(focused(), 'pay');
});

await test('Unfold: a form that goes with its page leaves no copy of itself behind', async () => {
    installMovingDom();
    const kit = await onThisPage('ui-motion');
    const view = await mount(
        h(kit.Unfold, {
            label: 'Levantar sigilo',
            trigger: (props) => h('button', { type: 'button', ...props }, 'Levantar sigilo'),
            children: () => h('input'),
        }),
    );
    await act(() => view.container.querySelector('button').click());
    await view.unmount();
    assert.equal(document.querySelectorAll('.ax-exit-layer').length, 0);
});

function Asker({ options, onAnswer }) {
    const confirm = ui.useConfirm();
    return h('button', { id: 'ask', onClick: async () => onAnswer(await confirm(options)) }, 'Excluir');
}

await test('useConfirm: asks in a dialog; the safe answer has the focus when the action destroys', async () => {
    installDom();
    const answers = [];
    const options = { title: 'Excluir a tarefa?', confirmLabel: 'Excluir tarefa', tone: 'danger' };
    const view = await mount(h(ui.ConfirmProvider, null, h(Asker, { options, onAnswer: (yes) => answers.push(yes) })));
    const button = (label) =>
        [...view.container.querySelectorAll('dialog button')].find((b) => b.textContent === label);
    const ask = () => act(() => view.container.querySelector('#ask').click());
    await ask();
    assert.equal(view.container.querySelector('dialog h2').textContent, 'Excluir a tarefa?');
    assert.equal(document.activeElement?.textContent, 'Cancelar');
    await act(() => button('Cancelar').click());
    await ask();
    await act(() => button('Excluir tarefa').click());
    await ask();
    await act(() =>
        view.container.querySelector('dialog').dispatchEvent(new window.Event('cancel', { cancelable: true })),
    );
    assert.deepEqual(answers, [false, true, false], 'Escape is a no');
    assert.equal(view.container.querySelector('dialog').open, false);
});

await test('useConfirm: outside the shell the browser asks', async () => {
    installDom();
    const asked = [];
    window.confirm = (text) => (asked.push(text), true);
    const answers = [];
    const options = { title: 'Excluir a tarefa?', description: 'Não dá para desfazer.', confirmLabel: 'Excluir' };
    const view = await mount(h(Asker, { options, onAnswer: (yes) => answers.push(yes) }));
    await act(() => view.container.querySelector('#ask').click());
    assert.deepEqual(asked, ['Excluir a tarefa?\n\nNão dá para desfazer.']);
    assert.deepEqual(answers, [true]);
});

/** What the browser hands to a visit that may dissolve the screen. */
const transition = () => ({
    skipped: false,
    finished: new Promise(() => {}),
    skipTransition() {
        this.skipped = true;
    },
});

await test('page changes: only a visit that brings another screen dissolves', () => {
    installMovingDom();
    assert.deepEqual(visitOptions('/erp', {}), {}, 'the public site is left alone');
    document.body.innerHTML = '<div data-ui-app><main><a href="/erp/x">Caso</a></main></div>';
    for (const quiet of [{ async: true }, { prefetch: true }, { only: ['runs'] }, { except: ['firm'] }]) {
        assert.deepEqual(visitOptions('/erp', quiet), {}, JSON.stringify(quiet));
    }
    const { viewTransition } = visitOptions('/erp', { only: [], except: [], async: false, prefetch: false });
    const turning = transition();
    viewTransition(turning);
    assert.equal(turning.skipped, false);
    assert.equal(document.documentElement.hasAttribute('data-turning'), true);
    document.body.querySelector('main').append(Object.assign(document.createElement('dialog'), { open: true }));
    const answered = transition();
    viewTransition(answered);
    assert.equal(answered.skipped, true, 'a dialog that closes with its answer folds into its button instead');
});

/** Layout as the browser tells it: `offsetTop` counts from the page, or from a part of it that is still moving. */
function installOffsets() {
    const layout = { moving: true };
    const offset = (get) => ({ get, configurable: true });
    Object.defineProperties(window.HTMLElement.prototype, {
        offsetLeft: offset(() => 0),
        offsetTop: offset(function top() {
            const order = this.tagName === 'LI' ? [...this.parentElement.children].indexOf(this) : 0;
            return (layout.moving ? 60 : 560) + order * 40;
        }),
        offsetParent: offset(() => document.body),
    });
    return layout;
}

await test('a list: a new row arrives, and what stays does not travel because the page had been moving', async () => {
    const film = installMovingDom();
    const layout = installOffsets();
    const list = (...ids) => h(motion.Lively, null, ...ids.map((id) => h('li', { key: id, id }, id)));
    const { rerender } = await mount(list('b'));
    layout.moving = false;
    await rerender(list('b', 'c'));
    await flush();
    assert.deepEqual(
        film.running.map(({ target }) => target.id),
        ['c'],
    );
    film.running.length = 0;
    await rerender(list('a', 'b', 'c'));
    await flush();
    const moved = film.running.map(({ target, frames }) => [target.id, frames[0].transform]);
    assert.deepEqual(moved, [
        ['a', 'translateY(-10px) scale(0.985)'],
        ['b', 'translate(0px, -40px)'],
        ['c', 'translate(0px, -40px)'],
    ]);
});

/** The kit listens to Inertia's announcements on the document it starts with. */
async function onThisPage(piece) {
    return import(`../node_modules/.cache/ui-tests/${piece}/index.mjs?page=${Math.random()}`);
}

await test('page changes: the same screen with new data stays; another one still dissolves', async () => {
    installMovingDom();
    const page = await onThisPage('ui-motion-page');
    document.body.innerHTML = '<div data-ui-app><main><div><h1>Processos</h1></div></main></div>';
    const announce = (component) =>
        document.dispatchEvent(new window.CustomEvent('inertia:beforeUpdate', { detail: { page: { component } } }));
    const visit = (component, options) => {
        const given = transition();
        const { viewTransition } = page.visitOptions('/erp', options);
        announce(component);
        viewTransition(given);
        return given.skipped;
    };
    page.enterScreen(document.querySelector('main'), 'Erp/Law/Cases/Index');
    assert.equal(visit('Erp/Law/Cases/Index', { preserveState: true }), true, 'a filter moves the rows, not the page');
    assert.equal(visit('Erp/Law/Cases/Show', { preserveState: true }), false);
    assert.equal(visit('Erp/Law/Cases/Index', { preserveState: false }), false, 'a new visit starts afresh');
});

const LIVE_SCREEN = `<div><header><h1>Processos</h1><p id="total">12 casos</p></header>
    <div id="column"><section id="first"><p id="name">Ação</p><select id="polo"><option>Ativo</option></select>
    <svg><text id="mark">a</text></svg></section><section id="second"></section></div></div>`;

async function liveScreen() {
    const film = installMovingDom();
    window.Element.prototype.getAnimations = () => [];
    document.body.innerHTML = `<main>${LIVE_SCREEN}</main>`;
    const stop = soften(document.querySelector('main'));
    const after = async (change) => {
        film.running.length = 0;
        change();
        await flush();
        return film.running.map((animation) => animation.target.id);
    };
    return { after, stop, byId: (id) => document.getElementById(id) };
}

await test('page changes: the new screen builds itself while the old one is still dissolving', async () => {
    const page = await bundle('resources/js/components/motion/pageTurn.ts', 'ui-motion-build');
    const { running } = installMovingDom();
    document.body.innerHTML = `<main><div>
        <header id="head">Caso</header>
        <nav id="tabs"><a>Processo</a><a>Despesas</a><a>Honorários</a></nav>
        <div style="background-color: rgba(0, 0, 0, 0); box-shadow: none"><section id="left">Resumo</section><section id="right">Sigilo</section></div>
    </div></main>`;
    page.enterScreen(document.querySelector('main'), 'Erp/Law/Cases/Show');
    assert.deepEqual(
        running.map(({ target }) => target.id),
        ['head', 'tabs', 'left', 'right'],
        'a row of tabs is one part',
    );
    const css = readFileSync('resources/css/app.css', 'utf8');
    const dissolve = Number(css.match(/--ax-duration-base:\s*(\d+)ms/)[1]);
    assert.ok(
        running.every(({ options }) => options.delay < dissolve),
        'no part waits for the old screen to be gone',
    );
});

await test('words that change in place: the old ones leave at the width they had', async () => {
    const film = installMovingDom();
    const says = (text) => h(motion.Swap, { value: text }, text);
    const { container, rerender } = await mount(says('Além de 2 já vencidos'));
    await rerender(says('qua., 23/12: 1 prazo'));
    const [before, now] = container.firstElementChild.children;
    assert.equal(now.textContent, 'qua., 23/12: 1 prazo');
    assert.equal(before.textContent, 'Além de 2 já vencidos');
    assert.deepEqual([before.inert, Boolean(now.inert)], [true, false], 'the old words are only for the eye');
    const { width, maxWidth } = before.style;
    assert.deepEqual({ width, maxWidth }, { width: '100px', maxWidth: 'none' }, 'a narrower successor cannot wrap it');
    await film.finish();
    assert.equal(container.textContent, 'qua., 23/12: 1 prazo');
});

await test('a screen that stays: changed words fade into the new ones, controls and drawings do not', async () => {
    const { after, stop, byId } = await liveScreen();
    assert.deepEqual(await after(() => (byId('total').firstChild.data = '3 casos')), ['total']);
    assert.deepEqual(await after(() => (byId('total').firstChild.data = '2 casos')), [], 'a counter stays quiet');
    const quiet = () => {
        byId('polo').firstElementChild.firstChild.data = 'Passivo';
        byId('mark').firstChild.data = 'b';
    };
    assert.deepEqual(await after(quiet), []);
    stop();
    assert.deepEqual(await after(() => (byId('name').firstChild.data = 'Outra')), [], 'stops with the page');
});

await test('a screen that stays: a part that joins moves in; a wholesale change is one calm fade', async () => {
    const { after, byId } = await liveScreen();
    const notice = Object.assign(document.createElement('p'), { id: 'notice', textContent: 'Caso salvo.' });
    const moved = await after(() => byId('first').prepend(notice));
    assert.ok(moved.includes('notice'), 'the notice opens its own room');
    const replaceAll = () => {
        for (let row = 0; row < 60; row++) byId('second').append(document.createElement('p'));
    };
    const film = await after(replaceAll);
    assert.equal(film.length, 1, 'not sixty movements at once');
});

await test('menu: folds into its button in sight, and a dialog opened from it folds there too', async () => {
    const film = installMovingDom();
    const kit = await onThisPage('ui-motion-ui');
    const Row = () => {
        const [open, setOpen] = React.useState(false);
        const items = [{ label: 'Registrar pagamento', onSelect: () => setOpen(true) }];
        return h(
            'div',
            null,
            h(kit.Menu, { label: 'Ações', items }),
            h(kit.Dialog, { open, onClose: () => setOpen(false), title: 'Pagamento' }, h('input', { id: 'valor' })),
        );
    };
    const view = await mount(h(Row));
    const button = view.container.querySelector('button');
    await act(() => button.click());
    await film.finish();
    await act(() => view.container.querySelector('[role="menuitem"]').click());
    const leaving = document.querySelector('.ax-exit-layer > *');
    assert.ok(leaving, 'the menu is seen leaving');
    assert.equal(leaving.hasAttribute('popover'), false, 'a popover that is not open is not drawn');
    assert.equal(focused(), 'valor');
    await film.finish();
    assert.equal(document.querySelectorAll('.ax-exit-layer').length, 0);
    await act(() => view.container.querySelector('dialog button[aria-label="Fechar"]').click());
    const landing = film.running.find(
        ({ frames }) => frames.at(-1)?.left === '10px' && frames.at(-1)?.height === '40px',
    );
    assert.ok(landing, 'the dialog lands in the button of the menu');
    await film.finish();
    assert.equal(document.querySelectorAll('.ax-exit-layer').length, 0);
});
