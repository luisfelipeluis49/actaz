// The case form sends the version it was opened with, and keeps sending that one after a refused save (#519).
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { installDom, mount } from './support/dom.mjs';
import { setPage } from './support/inertia-stub.mjs';

installDom();
const React = await import('react');
const alias = { '@inertiajs/react': 'tests/support/inertia-stub.mjs' };
const { default: CaseForm } = await bundle('resources/js/pages/Erp/Law/Cases/Form.tsx', 'ui-case-form-stale', alias);

const OPENED = '2026-12-20T10:00:00.123456Z';
const MESSAGE = 'Este processo mudou depois que você abriu esta página, e nada foi salvo.';

const props = (updatedAt, title) => ({
    firm: { id: 1, name: 'Escritório Teste' },
    legal_case: updatedAt && {
        id: 5,
        case_type: 'judicial',
        title,
        status: 'active',
        is_sealed: false,
        updated_at: updatedAt,
    },
    clients: [],
    members: [],
    practice_areas: [],
    client_polos: [],
    can_manage_sealed: false,
    team_candidates: [],
    default_level: 'normal',
});

async function open(updatedAt, errors) {
    installDom();
    setPage({ url: '/erp/juridico/cases/5/editar', props: { auth: { user: { name: 'Ana' }, permissions: [] } } });
    if (errors) globalThis.__INERTIA_FORM_ERRORS__ = errors;
    return mount(React.createElement(CaseForm, props(updatedAt, 'Título')));
}

const version = () => document.querySelector('input[name="updated_at"]');

await test('the form carries the version of the page, and a new case has none', async () => {
    await open(OPENED);
    assert.equal(version().value, OPENED);
    await open(null);
    assert.equal(version(), null);
});

await test('a refused save says why, links to the current case and still sends the old version', async () => {
    try {
        const { rerender } = await open(OPENED, { updated_at: MESSAGE });
        const title = document.querySelector('input[name="title"]');
        title.value = 'Digitado na aba antiga';
        await rerender(React.createElement(CaseForm, props('2026-12-20T11:00:00Z', 'Salvo por outra pessoa')));
        assert.equal(version().value, OPENED);
        assert.equal(document.querySelector('input[name="title"]').value, 'Digitado na aba antiga');
        const alert = document.querySelector('[role="alert"]');
        assert.match(alert.textContent, /nada foi salvo/);
        assert.doesNotMatch(document.body.textContent, /Revise os campos destacados/);
        assert.equal(alert.querySelector('a').getAttribute('href'), '/erp/juridico/cases/5/editar');
    } finally {
        delete globalThis.__INERTIA_FORM_ERRORS__;
    }
});

const unreadable = () => document.querySelector('input[name="keeps_unreadable_text"]');

await test('a case whose text no key opens has empty fields, a warning and a word for the server', async () => {
    installDom();
    setPage({ url: '/erp/juridico/cases/5/editar', props: { auth: { user: { name: 'Ana' }, permissions: [] } } });
    const page = props(OPENED, '');
    page.legal_case.has_unreadable_text = true;
    await mount(React.createElement(CaseForm, page));
    assert.equal(unreadable().value, '1');
    assert.equal(document.querySelector('input[name="title"]').value, '');
    assert.match(document.body.textContent, /Deixe os cinco em branco para mantê-lo/);
    assert.match(document.body.textContent, /não são buscadas pelo número/);
    // The five fields that the notice speaks of are all there, the subject as an optional one.
    for (const name of ['title', 'case_number', 'subject', 'opposing_party', 'description']) {
        assert.equal(document.querySelectorAll(`[name="${name}"]`).length, 1, name);
    }
    assert.equal(document.querySelector('[name="subject"]').required, false);

    await open(OPENED);
    assert.equal(unreadable(), null);
    assert.equal(document.querySelector('[name="subject"]'), null);
});
