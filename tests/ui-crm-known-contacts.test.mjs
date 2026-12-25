// A new lead with a known e-mail or phone (#519): the page asks, and keeps what was typed.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { act, installDom, mount } from './support/dom.mjs';
import { setPage } from './support/inertia-stub.mjs';

installDom();
const React = await import('react');
const alias = { '@inertiajs/react': 'tests/support/inertia-stub.mjs' };
const { default: Triage } = await bundle('resources/js/pages/Erp/Crm/Triage.tsx', 'ui-crm-known-contacts', alias);

const ASK = 'Já existe contato com este e-mail ou telefone. Escolha o que fazer.';
const MARIA = { id: 7, name: 'Maria Souza', contact_type: 'lead', matched_by: 'phone' };

const open = async (flash, errors) => {
    globalThis.__INERTIA_ERRORS__ = errors;
    setPage({ url: '/erp/crm/triagem', props: { auth: { permissions: [] } }, flash });
    const page = React.createElement(Triage, { firm: { name: 'Souza Advogados' }, legal_triage: true });
    const { container, unmount } = await mount(page);
    const button = (name) =>
        [...container.querySelectorAll('button')].find(
            (item) => (item.getAttribute('aria-label') ?? item.textContent.trim()) === name,
        );
    return { container, button, unmount };
};

const submit = (container) =>
    act(() => container.querySelector('form').dispatchEvent(new window.Event('submit', { bubbles: true })));
const posts = () => globalThis.__INERTIA_CALLS__.filter(([method]) => method === 'post');

await test('a new lead is sent without a decision', async () => {
    const { container, unmount } = await open({});
    assert.equal(container.querySelector('[data-question]'), null);
    await submit(container);
    const [[, url, data]] = posts();
    assert.equal(url, '/erp/crm/contacts');
    assert.equal('existing_contact_id' in data || 'another_person' in data, false);
    await unmount();
});

await test('the question names the known contact and sends the answer with what was typed', async () => {
    const { container, button, unmount } = await open({ known_contacts: [MARIA] }, { known_contact: ASK });
    await submit(container);

    const question = container.querySelector('[data-question]');
    assert.equal(document.activeElement, question, 'the question gets the focus');
    assert.match(question.textContent, /Já existe contato com este e-mail ou telefone/);
    assert.match(question.textContent, /Maria Souza.*mesmo telefone/);
    const link = question.querySelector('a');
    assert.equal(link.getAttribute('href'), '/erp/crm/contacts/7');
    assert.equal(link.getAttribute('target'), '_blank');

    await act(() => button('Adicionar assunto a Maria Souza').click());
    await act(() => button('É outra pessoa: salvar novo lead').click());
    const [first, add, another] = posts().map(([, , data]) => data);
    assert.deepEqual(add, { ...first, existing_contact_id: 7 });
    assert.deepEqual(another, { ...first, another_person: true });
    await unmount();
});

await test('who may not read contacts learns only that one exists', async () => {
    const { container, button, unmount } = await open({}, { known_contact: ASK });
    await submit(container);
    const question = container.querySelector('[data-question]');
    assert.match(question.textContent, /Você não tem acesso aos contatos/);
    assert.equal(question.querySelector('a, li'), null);
    assert.ok(button('É outra pessoa: salvar novo lead'));
    await unmount();
});

const type = (container, name, value) =>
    act(() => {
        const input = container.querySelector(`[name="${name}"]`);
        Object.getOwnPropertyDescriptor(window.HTMLInputElement.prototype, 'value').set.call(input, value);
        input.dispatchEvent(new window.Event('input', { bubbles: true }));
    });

await test('another e-mail or phone takes the question away, another name does not', async () => {
    for (const [field, value] of [
        ['email', 'outra@exemplo.test'],
        ['phone', '(11) 95555-4444'],
    ]) {
        const { container, unmount } = await open({ known_contacts: [MARIA] }, { known_contact: ASK });
        const question = () => container.querySelector('[data-question]');
        await submit(container);
        await type(container, 'name', 'Maria S. Souza');
        assert.ok(question(), 'the name does not choose the match');

        await type(container, field, value);
        assert.equal(question(), null, field);

        await submit(container);
        assert.equal(document.activeElement, question(), 'the next save asks again');
        const last = posts().at(-1)[2];
        assert.equal(last[field], value);
        assert.equal('another_person' in last, false);
        await unmount();
    }
});
