// The settings of the public website, and what the portal tells about the contact of the firm (ADR 0091).
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { act, installDom, mount } from './support/dom.mjs';
import { setPage } from './support/inertia-stub.mjs';

installDom();
const React = await import('react');
const alias = { '@inertiajs/react': 'tests/support/inertia-stub.mjs' };
const load = (file) => bundle(`resources/js/components/adm/site-identity/${file}.tsx`, `ui-revision-${file}`, alias);
const { useFormRevision, RevisionField } = await load('fields');
const h = React.createElement;

let saved;
function Probe({ loaded, error }) {
    const { revision, onSuccess } = useFormRevision(loaded);
    saved = onSuccess;
    return h('form', null, h(RevisionField, { revision, error }));
}
const sent = () => document.querySelector('input[name=revision]').value;

async function draw(t, element) {
    const view = await mount(element);
    t.after(view.unmount);
    return view;
}

await test('a refused form keeps its revision when the page gets the newer one', async (t) => {
    const view = await draw(t, h(Probe, { loaded: 3 }));
    await view.rerender(h(Probe, { loaded: 4, error: 'Alterado em outra aba.' }));
    assert.equal(sent(), '3', 'a second click is refused as well');
    assert.equal(document.querySelector('[role=alert]').textContent, 'Alterado em outra aba.');
});

await test('a saved form goes on with the next revision', async (t) => {
    await draw(t, h(Probe, { loaded: 3 }));
    await act(() => saved());
    assert.equal(sent(), '4');
});

await test('the content form sends its revision', async (t) => {
    const { WebsiteContentForm } = await load('WebsiteForms');
    const website = { revision: 7, saved: true, practice_areas: [], lawyers: [], area_options: [] };
    await draw(t, h(WebsiteContentForm, { base: '/adm/site-identity/1', website }));
    assert.equal(sent(), '7');
});

await test('the identity form sends its revision', async (t) => {
    const { IdentityForm } = await load('IdentityForm');
    await draw(t, h(IdentityForm, { firmId: 1, identity: { revision: 8, registrations: [] } }));
    assert.equal(sent(), '8');
});

await test('the notice of the portal names the published contact, or the one that the person has', async (t) => {
    setPage({ url: '/portal/privacidade', props: {} });
    const { default: Privacy } = await bundle('resources/js/pages/Portal/Privacy.tsx', 'ui-portal-privacy', alias);
    const page = (privacy_contact) =>
        h(Privacy, { firm: { name: 'Souza', oab_registration: null }, privacy_contact, privacy_version: '1' });
    const view = await draw(t, page({ email: 'lgpd@example.test', phone: '(11) 3456-7890' }));
    assert.match(view.container.textContent, /fale com o escritório: lgpd@example\.test ou \(11\) 3456-7890\./);
    await view.rerender(page({ email: null, phone: null }));
    assert.match(view.container.textContent, /use o contato que você já tem com o escritório\./);
});
