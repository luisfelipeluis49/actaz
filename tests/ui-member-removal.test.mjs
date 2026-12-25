// Removing a member asks who takes over the open work; resetting a second factor asks for proof (#519).
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { act, installDom, mount } from './support/dom.mjs';

installDom();
const React = await import('react');
const alias = { '@inertiajs/react': 'tests/support/inertia-adm-stub.mjs' };
const { MemberActions } = await bundle(
    'resources/js/components/adm/users/MemberActions.tsx',
    'ui-member-removal',
    alias,
);

const member = { id: 4, user_id: 9, name: 'Bia Lima', status: 'ativo', two_factor_enabled: true, revision: 3 };
const work = {
    counts: { deadlines: 2, tasks: 1 },
    successors: [
        { user_id: 5, name: 'Caio Reis', kinds: ['deadlines', 'tasks'] },
        { user_id: 6, name: 'Davi Melo', kinds: ['tasks'] },
    ],
    sees_all_cases: true,
};

/** Mounts the buttons of one member; `answers` are what the server says about the open work, in turn. */
async function render(answers, props = {}) {
    installDom();
    globalThis.__INERTIA_CALLS__ = [];
    globalThis.__INERTIA_ERRORS__ = null;
    const asked = [];
    globalThis.fetch = async (url) => {
        const answer = answers[Math.min(asked.length, answers.length - 1)];
        asked.push(url);
        return { ok: Boolean(answer), json: async () => answer };
    };
    const suspension = { memberId: null, reason: '', setReason() {}, start() {}, cancel() {} };
    const view = await mount(React.createElement(MemberActions, { member, suspension, askCode: true, ...props }));
    return { ...view, asked };
}

const dialog = () => document.querySelector('dialog[open]');
const press = (label) => act(() => document.querySelector(`[aria-label="${label}"]`).click());
const openRemoval = () => press('Remover Bia Lima do escritório');
const options = (kind) => [...document.getElementById(`hand-over-${kind}`).options].map((option) => option.textContent);
const submit = () =>
    act(() =>
        dialog()
            .querySelector('form')
            .dispatchEvent(new window.Event('submit', { bubbles: true, cancelable: true })),
    );
const choose = (kind, value) =>
    act(() => {
        const select = document.getElementById(`hand-over-${kind}`);
        select.value = value;
        select.dispatchEvent(new window.Event('change', { bubbles: true }));
    });

await test('only work that may have nobody offers "Sem responsável"', async () => {
    const view = await render([work]);
    await openRemoval();
    assert.deepEqual(view.asked, ['/adm/users/4/trabalho']);
    assert.ok(dialog().textContent.includes('Prazos (2)'));
    assert.deepEqual(options('deadlines'), ['Escolha…', 'Caio Reis']);
    assert.deepEqual(options('tasks'), ['Escolha…', 'Caio Reis', 'Davi Melo', 'Sem responsável']);
    assert.equal(document.getElementById('hand-over-cases'), null, 'nothing is asked about work that does not exist');
});

await test('the dialog says that confidential cases open for whoever takes the cases', async () => {
    const warning = 'A pessoa escolhida passa a ver os processos confidenciais que receber.';
    const successors = [{ user_id: 5, name: 'Caio Reis', kinds: ['cases'] }];
    await render([{ ...work, counts: { cases: 1 }, successors }]);
    await openRemoval();
    const hint = document.getElementById(document.getElementById('hand-over-cases').getAttribute('aria-describedby'));
    assert.equal(hint.textContent, warning);
    await render([work]);
    await openRemoval();
    assert.ok(!dialog().textContent.includes(warning), 'other work gives no access');
});

await test('the answers go with the removal', async () => {
    await render([work]);
    await openRemoval();
    await choose('deadlines', '5');
    await choose('tasks', 'ninguem');
    await submit();
    const [[method, url, data]] = globalThis.__INERTIA_CALLS__;
    assert.deepEqual([method, url, data.deadlines, data.tasks], ['delete', '/adm/users/4', '5', 'ninguem']);
    assert.equal(dialog(), null, 'the dialog closes once the member is gone');
});

await test('a refusal keeps the dialog, shows the reason and counts again', async () => {
    const view = await render([work, { ...work, counts: { deadlines: 3 } }]);
    await openRemoval();
    globalThis.__INERTIA_ERRORS__ = { deadlines: 'Escolha quem assume os prazos.' };
    await submit();
    await act(() => globalThis.__INERTIA_FORM_OPTIONS__.onError());
    assert.ok(dialog().textContent.includes('Escolha quem assume os prazos.'));
    assert.equal(view.asked.length, 2);
    assert.ok(dialog().textContent.includes('Prazos (3)'));
});

await test('without the numbers nobody can be removed', async () => {
    await render([null]);
    await openRemoval();
    assert.ok(dialog().querySelector('[role="alert"]').textContent.includes('Não foi possível contar'));
    const confirm = [...dialog().querySelectorAll('button')].find((button) => button.textContent.trim() === 'Remover');
    assert.ok(confirm.disabled);
});

await test('an administrator who does not see every case is told so', async () => {
    await render([{ ...work, sees_all_cases: false }]);
    await openRemoval();
    assert.ok(dialog().textContent.includes('Os números contam só o que você pode ver.'));
});

await test('work of somebody who left is handed over without a removal', async () => {
    const { LeftWork } = await bundle('resources/js/components/adm/users/LeftWork.tsx', 'ui-left-work', alias);
    await render([work]);
    await mount(React.createElement(LeftWork, { member: { ...member, removed: true, left_work: true } }));
    await press('Transferir o trabalho de Bia Lima');
    assert.ok(dialog().textContent.includes('Esta pessoa já saiu do escritório'));
    assert.ok(!dialog().textContent.includes('Também terminam'), 'nothing else ends now');
    await choose('deadlines', '5');
    await choose('tasks', '6');
    await submit();
    const [[method, url]] = globalThis.__INERTIA_CALLS__;
    assert.deepEqual([method, url], ['post', '/adm/users/4/trabalho']);
});

await test('the reset of a second factor asks for the code only from who uses one', async () => {
    const label = 'Redefinir 2FA de Bia Lima';
    await render([work]);
    await press(label);
    assert.ok(document.getElementById('reset-2fa-password'));
    assert.ok(document.getElementById('reset-2fa-code'));
    await render([work], { askCode: false });
    await press(label);
    assert.equal(document.getElementById('reset-2fa-code'), null);
});
