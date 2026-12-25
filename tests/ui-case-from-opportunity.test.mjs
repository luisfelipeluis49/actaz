// A won opportunity becomes a case (#498): what the form of the new case suggests. The entry on the contact page is
// tested in ui-crm-contact.test.mjs.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { act, installDom, mount } from './support/dom.mjs';
import { setPage } from './support/inertia-stub.mjs';

installDom();
const React = await import('react');
const alias = { '@inertiajs/react': 'tests/support/inertia-stub.mjs' };
const { default: CaseForm } = await bundle('resources/js/pages/Erp/Law/Cases/Form.tsx', 'ui-case-suggestion', alias);
const h = React.createElement;

async function render(element, props = {}) {
    installDom();
    const user = { name: 'Ana Souza', email: 'ana@escritorio.test' };
    setPage({ url: '/erp', props: { auth: { user, permissions: [] }, errors: {}, ...props } });
    return mount(element);
}

const AREAS = [
    { value: 'direito-de-familia-e-sucessoes', label: 'Direito de Família e Sucessões' },
    { value: 'direito-penal', label: 'Direito Penal' },
];

const HINT = 'Sugerida pela área da oportunidade';
const isHinted = () => document.body.textContent.includes(HINT);
const field = (name) => document.querySelector(`[name="${name}"]`);

const formWith = (suggestion) =>
    render(
        h(CaseForm, {
            firm: { id: 1, name: 'Escritório Teste' },
            legal_case: null,
            suggestion,
            clients: [{ id: 3, name: 'Maria Lima' }],
            members: [],
            practice_areas: AREAS,
            client_polos: [],
            can_manage_sealed: false,
        }),
    );

async function chosenWith(suggestion) {
    const view = await formWith(suggestion);
    const chosen = ['contact_id', 'practice_area'].map((name) => field(name).value);
    const hinted = isHinted();
    const action = document.querySelector('form').getAttribute('action');
    await view.unmount();
    return { chosen, hinted, action };
}

await test('case form: the client and the area of the opportunity are chosen, and the hint says where from', async () => {
    const action = '/erp/juridico/processos';
    const family = { contact_id: 3, practice_area: 'direito-de-familia-e-sucessoes' };
    assert.deepEqual(await chosenWith(family), {
        chosen: ['3', 'direito-de-familia-e-sucessoes'],
        hinted: true,
        action,
    });
    const other = { contact_id: 3, practice_area: null };
    assert.deepEqual(await chosenWith(other), { chosen: ['3', ''], hinted: false, action });
    assert.deepEqual(await chosenWith(null), { chosen: ['', ''], hinted: false, action });
});

await test('case form: the hint goes away when the person chooses another area', async () => {
    const view = await formWith({ contact_id: 3, practice_area: 'direito-penal' });
    const choose = (value) =>
        act(() => {
            field('practice_area').value = value;
            field('practice_area').dispatchEvent(new window.Event('change', { bubbles: true }));
        });
    await choose('direito-de-familia-e-sucessoes');
    assert.equal(isHinted(), false);
    assert.equal(field('practice_area').value, 'direito-de-familia-e-sucessoes');
    await choose('direito-penal');
    assert.equal(isHinted(), true);
    await view.unmount();
});
