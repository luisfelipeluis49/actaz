// Portal magic-link confirmation (#176): the GET page never consumes the link; only an explicit click POSTs it.
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { test } from 'node:test';

import { bundle, readRepoFile } from './support/bundle.mjs';
import { act, installDom, mount } from './support/dom.mjs';
import { setPage } from './support/inertia-stub.mjs';

installDom();
const React = await import('react');
const alias = { '@inertiajs/react': 'tests/support/inertia-stub.mjs' };
const { default: MagicConfirm } = await bundle('resources/js/pages/Portal/MagicConfirm.tsx', 'ui-portal-magic', alias);
const h = React.createElement;

const TOKEN = 'tok_SECRET-9f8e7d6c5b4a3210';
const FIRM = {
    name: 'Souza & Lima Advogados',
    slug: 'souza-lima',
    oab_registration: 'OAB/SP 12.345',
    phone: '(11) 3333-4444',
    whatsapp_number: null,
};

async function render(props, errors = {}) {
    installDom();
    setPage({ url: '/portal/magic', props: {} });
    globalThis.__INERTIA_FORM_ERRORS__ = errors;
    const view = await mount(h(MagicConfirm, { firm: FIRM, ...props }));
    globalThis.__INERTIA_FORM_ERRORS__ = undefined;
    return view;
}

const submitButton = () => document.querySelector('button[type="submit"]');
const hrefs = () => [...document.querySelectorAll('a')].map((a) => [a.getAttribute('href'), a.textContent.trim()]);

await test('with a token: nothing is submitted on mount and the token is never shown', async () => {
    await render({ token: TOKEN, has_token: true });
    assert.deepEqual(globalThis.__INERTIA_CALLS__, [], 'no auto-submit on mount');
    assert.ok(!document.body.textContent.includes(TOKEN), 'raw token not in visible text');
    assert.ok(!document.body.innerHTML.includes(TOKEN), 'raw token not in the DOM at all');
    assert.equal(document.querySelector('h1').textContent, 'Confirmar acesso ao portal');
    assert.match(document.body.textContent, /Souza & Lima Advogados/);
    assert.equal(submitButton().textContent.trim(), 'Confirmar acesso ao portal');
});

await test('with a token: clicking the button POSTs /portal/magic with { token }', async () => {
    await render({ token: TOKEN, has_token: true });
    await act(() => submitButton().click());
    assert.deepEqual(globalThis.__INERTIA_CALLS__, [['post', '/portal/magic', { token: TOKEN }]]);
});

await test('with a token: links to the 6-digit code and to a new link', async () => {
    await render({ token: TOKEN, has_token: true });
    const links = hrefs();
    assert.ok(links.some(([href, text]) => href === '/portal/codigo' && text === 'Usar código de 6 dígitos'));
    assert.ok(links.some(([href, text]) => href === '/portal/entrar' && text === 'Solicitar novo link'));
});

await test('with a token: form.errors.token is shown inline and linked to the button', async () => {
    await render({ token: TOKEN, has_token: true }, { token: 'Este link expirou ou já foi utilizado.' });
    const alert = document.querySelector('[role="alert"]');
    assert.equal(alert.textContent, 'Este link expirou ou já foi utilizado.');
    assert.equal(submitButton().getAttribute('aria-describedby'), alert.id);
});

await test('without a token: missing-link message, no submit button, links to request a new access', async () => {
    await render({ token: '', has_token: false });
    assert.equal(submitButton(), null);
    assert.equal(document.querySelector('form'), null);
    const status = document.querySelector('[data-magic="missing"]');
    assert.equal(status.getAttribute('role'), 'status');
    assert.match(status.textContent, /incompleto/);
    const links = hrefs();
    assert.ok(links.some(([href, text]) => href === '/portal/entrar' && text === 'Solicitar novo acesso'));
    assert.ok(links.some(([href, text]) => href === '/portal/codigo' && text === 'Tenho um código de 6 dígitos'));
    assert.deepEqual(globalThis.__INERTIA_CALLS__, []);
});

await test('static: semantic tokens only, no innerHTML injection, no token logging or storage', async () => {
    const source = await readFile(readRepoFile('resources/js/pages/Portal/MagicConfirm.tsx'), 'utf8');
    assert.doesNotMatch(source, /\b(slate|gray|zinc|neutral|stone|blue|red|green|amber|yellow)-\d{2,3}\b/);
    assert.doesNotMatch(source, /\b(bg|text)-(white|black)\b/);
    assert.doesNotMatch(source, /dangerouslySetInnerHTML/);
    assert.doesNotMatch(source, /console\.|localStorage|sessionStorage|useEffect/);
});
