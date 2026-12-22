// The assistant of the shell (#394): the panel, its task cards and what the person can do with them,
// against a small stand-in for the server. Real movement is checked in a browser; happy-dom has none.
import assert from 'node:assert/strict';
import { after, test } from 'node:test';

import { runsOf } from './support/agent-panel.fixture.mjs';
import {
    $,
    $$,
    buttonNamed,
    bundleAssistant,
    click,
    settle,
    start,
    type,
    unmountAll,
    until,
} from './support/assistant.mjs';
import { act, installDom, key, mount } from './support/dom.mjs';
import { setPage } from './support/inertia-stub.mjs';

installDom();
const React = await import('react');
const parts = await bundleAssistant('ui-assistant');
const h = React.createElement;

const views = () => [h(parts.AssistantPill, { key: 'pill' }), h(parts.AssistantDock, { key: 'dock' })];
const shell = (options) => start(parts, views, options);

const pill = () => $('[data-assistant="pill"]');
const panel = () => $('[data-assistant="panel"]');
const field = () => $('[data-assistant="panel"] textarea[name="prompt"]');
const card = (id) => $(`[data-card="${id}"]`);
const posts = (view) => view.server.calls.filter(({ method }) => method === 'POST');
const reloads = () => globalThis.__INERTIA_CALLS__.filter(([method]) => method === 'reload').length;
const focusIsOn = (element) => document.activeElement === element;

/** A panel that is open and has its task, unfolded. */
async function withTask(name, extra = {}) {
    await unmountAll();
    const [one] = runsOf(name);
    Object.assign(one, extra);
    const view = await shell({ runs: [one], open: true });
    await until(() => Boolean(card(one.id)), 'the card');
    const row = card(one.id).querySelector('[data-card-row]');
    if (row.getAttribute('aria-expanded') !== 'true') await click(row);
    return { view, one, inCard: (words) => buttonNamed(words, card(one.id)) };
}

after(unmountAll);

await test('the pill opens the panel with the cursor in it; Escape folds it and gives the focus back', async () => {
    await unmountAll();
    await shell();
    assert.equal(Boolean(panel()), false);
    await click(pill());
    await until(() => Boolean(field()), 'the composer');
    await until(() => focusIsOn(field()), 'the cursor in the composer');
    assert.equal(pill().getAttribute('aria-expanded'), 'true');
    await act(() => key(field(), 'Escape'));
    assert.equal(Boolean(panel()), false);
    assert.equal(focusIsOn(pill()), true, 'focus returns to the pill');
    await act(() => key(document.body, 'j', { ctrlKey: true }));
    assert.equal(Boolean(panel()), true, 'Ctrl J opens it too');
    await click(buttonNamed('Recolher assistente'));
    assert.equal(Boolean(panel()), false);
});

await test('Escape in a select folds neither the card nor the panel', async () => {
    await unmountAll();
    await shell({ open: true });
    await until(() => Boolean(field()), 'the composer');
    await act(() => key($('[data-assistant="panel"] select'), 'Escape'));
    assert.equal(Boolean(panel()), true);
    const { one } = await withTask('toReview');
    await act(() => key(card(one.id).querySelector('select'), 'Escape'));
    assert.equal(Boolean(panel()), true);
    assert.equal(card(one.id).querySelector('[data-card-row]').getAttribute('aria-expanded'), 'true');
});

await test('asking sends the words, empties the field and shows the new task', async () => {
    await unmountAll();
    const view = await shell({ open: true });
    await until(() => Boolean(field()), 'the composer');
    await type(field(), 'Quais prazos vencem hoje?');
    await act(() => key(field(), 'Enter'));
    await until(() => $$('[data-card]').length === 1, 'the card');
    assert.deepEqual(
        posts(view).map(({ path, body }) => [path, body.prompt]),
        [['', 'Quais prazos vencem hoje?']],
    );
    assert.equal(field().value, '');
    assert.match($('[data-card]').textContent, /Quais prazos vencem hoje\?/);
});

await test('a plan is approved for the revision on screen, and the task starts', async () => {
    const { view, one, inCard } = await withTask('toReview');
    const revision = one.plan_revision;
    await click(inCard('Aprovar e executar'));
    await until(() => Boolean(inCard('Parar')), 'the start');
    assert.equal(posts(view).length, 1);
    assert.equal(posts(view)[0].path, `/${one.session_id}/runs/${one.id}/plan/aprovar`);
    assert.equal(posts(view)[0].body.plan_revision, revision);
});

await test('a refused plan is not executed and says so', async () => {
    const { view, one, inCard } = await withTask('toReview');
    await click(inCard('Cancelar'));
    const row = () => card(one.id).querySelector('[data-card-row]');
    /* It has nothing to show, so the card folds. */
    await until(() => row().getAttribute('aria-expanded') === 'false', 'the card to fold');
    assert.match(row().textContent, /Cancelada/);
    assert.equal(posts(view)[0].path, `/${one.session_id}/runs/${one.id}/plan/cancelar`);
    await click(row());
    assert.match(card(one.id).textContent, /O plano não foi executado/);
    await until(() => !inCard('Aprovar e executar'), 'the approval to go');
});

await test('an approved action links to its record and reloads the page once; a rejected one does not', async () => {
    const { view, one, inCard } = await withTask('withActions');
    const link = () => card(one.id).querySelector('[data-action-open]');
    await click(inCard('Aprovar'));
    await until(() => Boolean(link()), 'the record link');
    assert.equal(link().getAttribute('href'), '/erp/juridico/agenda?legal_case_id=3');
    assert.equal(reloads(), 1);
    await until(() => card(one.id).querySelectorAll('[data-status="pending"]').length === 1, 'one left');
    await click(card(one.id).querySelector('[data-status="pending"]').querySelectorAll('button')[1]);
    await until(() => Boolean(card(one.id).querySelector('[data-status="rejected"]')), 'the rejection');
    assert.equal(reloads(), 1, 'nothing was created');
    assert.deepEqual(
        posts(view).map(({ path }) => path.split('/').at(-1)),
        ['aprovar', 'rejeitar'],
    );
});

await test('a refusal from the server is shown in the card and nothing is reloaded', async () => {
    const { view, one, inCard } = await withTask('withActions');
    const words = 'O prazo informado já passou.';
    view.server.refuse(422, words, { due_on: [words] });
    await click(inCard('Aprovar'));
    await until(() => card(one.id).textContent.includes(words), 'the refusal');
    assert.equal(Boolean(card(one.id).querySelector('[role="alert"]')), true);
    assert.equal(card(one.id).querySelectorAll('[data-status="pending"]').length, 2);
    assert.equal(reloads(), 0);
});

await test('the panel, its tasks and its draft stay across a page change', async () => {
    const { view, one } = await withTask('answered');
    await type(field(), 'Texto pela metade');
    const before = panel();
    setPage({ url: '/erp/crm/contacts', props: {} });
    await view.redraw();
    await settle();
    assert.equal(panel() === before, true, 'the same panel');
    assert.equal(field().value, 'Texto pela metade');
    assert.equal(Boolean(card(one.id)), true);
});

await test('"Tentar de novo" asks once more in the same conversation, and the old card drops it', async () => {
    const { view, one, inCard } = await withTask('busy');
    await click(inCard('Tentar de novo'));
    await until(() => $$('[data-card]').length === 2, 'the new card');
    const [{ path, body }] = posts(view);
    assert.equal(path, `/${one.session_id}/runs`);
    assert.equal(body.prompt, one.prompt);
    await until(() => !inCard('Tentar de novo'), 'the button to go');
});

await test('"Tentar de novo" of a workflow starts a conversation of its own', async () => {
    const { view, inCard } = await withTask('busy', { workflow_key: 'resposta_lgpd' });
    await click(inCard('Tentar de novo'));
    await until(() => posts(view).length === 1, 'the request');
    assert.equal(posts(view)[0].path, '');
    assert.equal(posts(view)[0].body.workflow_key, 'resposta_lgpd');
});

await test('reduced motion: nothing is animated', async () => {
    const counted = async (reduced) => {
        await unmountAll();
        let calls = 0;
        const media = { '(prefers-reduced-motion: reduce)': reduced };
        await shell({ runs: runsOf('answered'), media });
        document.getAnimations = () => [];
        window.HTMLElement.prototype.getAnimations = () => [];
        window.HTMLElement.prototype.animate = () => {
            calls += 1;
            return { finished: Promise.resolve(), cancel() {}, finish() {}, addEventListener() {} };
        };
        await click(pill());
        await until(() => $$('[data-card]').length === 1, 'the card');
        await click($('[data-card-row]'));
        await click($('[data-card-row]'));
        await click(buttonNamed('Recolher assistente'));
        await unmountAll();
        return calls;
    };
    assert.ok((await counted(false)) > 0, 'the check sees animations');
    assert.equal(await counted(true), 0);
});

await test('an answer never shows the backticks a model puts around sources and words (#432)', async () => {
    const answer =
        'O prazo está `em andamento` `[processo:19]` e vence em **`02/02/2027`** `prazo fatal [processo:19]`` .';
    const citations = [
        { ref_key: 'processo:19', kind: 'processo', id: 19, label: 'Processo #19', href: '/erp/juridico/cases/19' },
    ];
    const [one] = runsOf('answered');
    const view = await mount(h(parts.Answer, { run: { ...one, answer, citations, fabricated_citations: [] } }));
    try {
        const box = view.container.querySelector('section[aria-label="Resposta"] .ax-foldable-text');
        assert.equal(box.textContent, 'O prazo está em andamento 1 e vence em 02/02/2027 prazo fatal 1 .');
        assert.equal(box.querySelectorAll('a[href="/erp/juridico/cases/19"]').length, 2);
    } finally {
        await view.unmount();
    }
});

await test('answer renders headings, bold, lists and citations safely without interpreting raw HTML (#418)', async () => {
    const answer = [
        '### Prazos da semana',
        'Resumo com **prazo fatal** no [processo:19].',
        '* Contestação no [processo:19] e [título:7]',
        '- Item sem vínculo [sem fonte vinculada]',
        '1. Conferir **petição** com <img src="x" onerror="alert(1)">',
        '2. Protocolar antes das 18h',
    ].join('\n');
    const citations = [
        { ref_key: 'processo:19', kind: 'processo', id: 19, label: 'Processo #19', href: '/erp/juridico/cases/19' },
        {
            ref_key: 'titulo:7',
            kind: 'titulo',
            id: 7,
            label: 'Título #7',
            href: '/erp/financeiro/titulos?kind=receber',
        },
    ];
    const [one] = runsOf('answered');
    const view = await mount(h(parts.Answer, { run: { ...one, answer, citations, fabricated_citations: [] } }));
    try {
        const box = view.container.querySelector('section[aria-label="Resposta"] .ax-foldable-text');
        assert.equal(box.querySelector('h5')?.textContent, 'Prazos da semana');
        assert.deepEqual(
            [...box.querySelectorAll('strong')].map((el) => el.textContent),
            ['prazo fatal', 'petição'],
        );
        assert.equal(box.querySelectorAll('ul > li').length, 2);
        assert.equal(box.querySelectorAll('ol > li').length, 2);
        assert.equal(box.querySelectorAll('img').length, 0, 'raw HTML stays literal text');
        assert.ok(box.textContent.includes('<img src="x" onerror="alert(1)">'));
        assert.equal(box.textContent.includes('###'), false);
        assert.equal(box.textContent.includes('**'), false);
        const links = [...box.querySelectorAll('a')].map((a) => [a.getAttribute('href'), a.textContent]);
        assert.deepEqual(links.slice(0, 3), [
            ['/erp/juridico/cases/19', '1'],
            ['/erp/juridico/cases/19', '1'],
            ['/erp/financeiro/titulos?kind=receber', '2'],
        ]);
    } finally {
        await view.unmount();
    }
});
