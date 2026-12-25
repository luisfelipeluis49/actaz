// The ready answer of a deletion request follows the chosen decision and never overwrites what was typed (#519).
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { act, installDom, mount } from './support/dom.mjs';
import { setPage } from './support/inertia-stub.mjs';

installDom();
const React = await import('react');
const alias = { '@inertiajs/react': 'tests/support/inertia-adm-stub.mjs' };
const { default: Page } = await bundle('resources/js/pages/Erp/Adm/LgpdRequestShow.tsx', 'ui-lgpd-answer', alias);

const request = {
    id: 5,
    request_type: 'eliminacao',
    channel: 'manual',
    received_on: '2026-12-01',
    due_on: '2026-12-16',
    status: 'recebida',
    response_text: 'Texto de antes da decisão',
    response_saved: false,
    response_templates: { atendida: 'Mantido em parte', negada_parcial: 'Mantido em parte', negada: 'Recusada' },
    can_decide_deletion: true,
    revision: 3,
};
const preview = { can_erase_completely: false, requires_partial_anonymization: true, categories: [] };

async function open() {
    installDom();
    setPage({ url: '/adm/lgpd/5', props: { auth: { user: { id: 1, name: 'Ana' }, permissions: [] } } });
    const view = await mount(
        React.createElement(Page, {
            firm: { id: 1, name: 'Souza' },
            request,
            contact: null,
            events: [],
            deletion_preview: preview,
        }),
    );
    const answer = view.container.querySelector('textarea[aria-label="Resposta ao titular"]');
    const decision = view.container.querySelector('select');
    const choose = (value) =>
        act(() => {
            decision.value = value;
            decision.dispatchEvent(new window.Event('change', { bubbles: true }));
        });
    const type = (value) =>
        act(() => {
            // Set through the prototype setter so React's value tracker sees the change.
            Reflect.set(Object.getPrototypeOf(answer), 'value', value, answer);
            answer.dispatchEvent(new window.Event('input', { bubbles: true }));
        });
    const submit = (label) =>
        act(() =>
            [...view.container.querySelectorAll('button')].find((button) => button.textContent === label).click(),
        );
    const posted = () => globalThis.__INERTIA_CALLS__.at(-1)[2];
    return { answer, choose, type, submit, posted };
}

await test('the ready answer changes with the decision and typed text stays', async () => {
    const { answer, choose, type } = await open();
    assert.equal(answer.value, 'Mantido em parte');
    await choose('negada');
    assert.equal(answer.value, 'Recusada');
    await type('Escrito pela equipe');
    await choose('negada_parcial');
    assert.equal(answer.value, 'Escrito pela equipe');
});

await test('a decision saves a response text only when one was typed', async () => {
    const { type, submit, posted } = await open();
    await submit('Executar decisão de eliminação');
    assert.equal(posted().response_text, null);
    assert.equal(posted().status, 'negada_parcial');
    await type('Escrito pela equipe');
    await submit('Executar decisão de eliminação');
    assert.equal(posted().response_text, 'Escrito pela equipe');
});
