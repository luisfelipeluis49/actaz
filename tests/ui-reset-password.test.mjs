// The page of the reset link takes the secret out of the address bar and still sends it (#519, ADR 0062).
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { act, installDom, mount } from './support/dom.mjs';

installDom();
const React = await import('react');
const alias = { '@inertiajs/react': 'tests/support/inertia-stub.mjs' };
const ResetPassword = (await bundle('resources/js/pages/Auth/ResetPassword.tsx', 'ui-reset-password', alias)).default;

async function openAt(hash) {
    installDom();
    globalThis.__INERTIA_CALLS__ = [];
    window.location.hash = hash;
    return mount(React.createElement(ResetPassword));
}

await test('the router replaces the address, because it would write the link back', async () => {
    const view = await openAt(`#token-1.${Buffer.from('ana@escritorio.test').toString('base64url')}`);
    const options = { url: '/erp', preserveState: true, preserveScroll: true };
    assert.deepEqual(globalThis.__INERTIA_CALLS__, [['replace', options]]);
    const form = view.container.querySelector('form');
    await act(() => form.dispatchEvent(new window.Event('submit', { bubbles: true, cancelable: true })));
    const [method, url, data] = globalThis.__INERTIA_CALLS__.at(-1);
    assert.deepEqual(
        [method, url, data.token, data.email],
        ['post', '/redefinir-senha', 'token-1', 'ana@escritorio.test'],
    );
});

await test('without a link there is no form, only the way to a new one', async () => {
    const view = await openAt('');
    assert.equal(view.container.querySelector('form'), null);
    assert.ok(view.container.querySelector('a[href="/esqueci-senha"]'));
});
