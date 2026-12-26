// The state of the WhatsApp connection: what was confirmed at Meta, why it is not connected and how to check again.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { act, installDom, mount } from './support/dom.mjs';
import { setPage } from './support/inertia-stub.mjs';

installDom();
const React = await import('react');
const h = React.createElement;
const alias = { '@inertiajs/react': 'tests/support/inertia-adm-stub.mjs' };
const Page = (await bundle('resources/js/pages/Erp/Adm/Whatsapp.tsx', 'ui-whatsapp-connection', alias)).default;

const refused = {
    id: 1,
    waba_id: '102290129340398',
    phone_number_id: '106540352242922',
    display_phone_number: null,
    status: 'error',
    revision: 2,
    configured_at: 1798200000,
    configured_by_name: 'Ana',
    last_webhook_at: null,
    last_error_code: 'missing_management',
    number_verified_at: null,
    subscribed_at: null,
    checked_at: 1798200000,
    unreadable_message_at: null,
    verified_name: null,
    meta_display_phone: null,
    app_name: null,
    has_access_token: true,
    has_verify_token: true,
};

async function render(connection, providerConfigured = true, flashed = {}) {
    installDom();
    setPage({ url: '/adm/whatsapp', props: { auth: { user: { id: 1, name: 'Ana' }, permissions: [] }, ...flashed } });
    return mount(
        h(Page, {
            firm: { id: 7, name: 'Souza Advogados' },
            connection,
            webhook_url: 'https://erp.actaz.test/webhooks/whatsapp',
            provider_configured: providerConfigured,
            app_secret_configured: true,
        }),
    );
}

const status = (view) => view.container.querySelector('#whatsapp-status').textContent;
const sent = () => globalThis.__INERTIA_CALLS__.filter(([method]) => method !== 'visit');
const button = (view, text) =>
    [...view.container.querySelectorAll('button')].find((element) => element.textContent.trim() === text);

await test('a refused connection says what to do and can be checked again', async () => {
    const view = await render(refused);
    assert.ok(status(view).includes('Salvo, mas ainda não conectado.'));
    assert.ok(status(view).includes('O token não tem a permissão whatsapp_business_management'));
    await act(() => button(view, 'Verificar de novo').click());
    assert.deepEqual(
        sent().map(([method, url]) => [method, url]),
        [['post', '/adm/whatsapp/7/check']],
    );
});

await test('a confirmed connection shows the number to compare and the parts', async () => {
    const view = await render({
        ...refused,
        status: 'connected',
        last_error_code: null,
        number_verified_at: 1798200000,
        subscribed_at: 1798200000,
        verified_name: 'Souza Advogados',
        meta_display_phone: '+55 11 3333-0000',
        unreadable_message_at: 1798200000,
    });
    const page = view.container.textContent;
    assert.ok(page.includes('+55 11 3333-0000 · Souza Advogados'));
    assert.ok(page.includes('Sim, desde'));
    assert.ok(page.includes('nome de usuário'));
    assert.ok(!page.includes('ainda não conectado'));
});

await test('every reason that the server keeps has its own sentence', async () => {
    const source = readFileSync('src/services/whatsapp/meta/check.rs', 'utf8');
    const codes = [...source.matchAll(/Self::\w+ => "([a-z_]+)",/g)].map(([, code]) => code);
    assert.ok(codes.length >= 15);
    const words = (await bundle('resources/js/i18n/whatsapp.ts', 'ui-whatsapp-words', alias)).whatsappText;
    for (const code of [...codes, 'not_checked']) assert.ok(words.check.reasons[code], code);
});

await test('without the Meta provider there is nothing to check', async () => {
    const view = await render({ ...refused, status: 'connected', last_error_code: null }, false);
    assert.ok(view.container.textContent.includes('Não se aplica (modo simulado)'));
    assert.equal(button(view, 'Verificar de novo'), undefined);
});

const waiting = {
    ...refused,
    last_error_code: 'number_not_registered',
    number_verified_at: 1798200000,
    meta_display_phone: '+55 11 3333-0000',
};
const pinField = (view) => view.container.querySelector('input#pin');

async function typePin(view, value) {
    const field = pinField(view);
    const setter = Object.getOwnPropertyDescriptor(Object.getPrototypeOf(field), 'value');
    await act(() => {
        setter.set.call(field, value);
        field.dispatchEvent(new window.Event('input', { bubbles: true }));
    });
}

await test('the PIN is asked for only while the number is not registered', async () => {
    assert.ok(pinField(await render(waiting)));
    for (const [connection, asksMeta] of [
        [refused, true],
        [{ ...waiting, status: 'connected', last_error_code: null }, true],
        [{ ...waiting, last_error_code: 'registration_pending' }, true],
        [waiting, false],
        [null, true],
    ]) {
        assert.equal(pinField(await render(connection, asksMeta)), null);
    }
});

await test('the field takes digits only, stays readable and warns before it sends', async () => {
    const view = await render(waiting);
    const form = pinField(view).closest('form');
    assert.equal(pinField(view).type, 'text');
    assert.equal(pinField(view).getAttribute('autocomplete'), 'off');
    assert.match(form.textContent, /deixa de funcionar no aplicativo/);
    assert.match(form.textContent, /ninguém consegue lê-lo depois/);
    assert.match(form.textContent, /digite o PIN que já existe/);
    assert.match(form.textContent, /já pediu o registro aqui, use o mesmo PIN/);
    await typePin(view, '04a82 13');
    assert.equal(pinField(view).value, '048213');
    await act(async () => form.dispatchEvent(new window.Event('submit', { bubbles: true, cancelable: true })));
    const dialog = document.querySelector('dialog[open]');
    assert.match(dialog.textContent, /\+55 11 3333-0000 deixa de funcionar/);
    assert.ok(!dialog.textContent.includes('048213'));
    assert.deepEqual(sent(), [], 'nothing leaves before the yes');
    const yes = [...dialog.querySelectorAll('button')].find((item) => item.textContent.trim() === 'Registrar número');
    await act(async () => yes.click());
    const [method, url, data] = sent()[0];
    assert.deepEqual(
        [method, url, data],
        ['post', '/adm/whatsapp/7/register', { pin: '048213', expected_revision: 2 }],
    );
});

const alerts = (view) =>
    [...view.container.querySelectorAll('[role="alert"]')].map((item) => item.textContent).filter(Boolean);
const KEEP_THE_PIN = 'A Meta não confirmou o registro. Guarde este PIN.';

await test('the warning names the limit of Meta, and the hint the numbers that need no PIN', async () => {
    const form = pinField(await render(waiting)).closest('form');
    assert.match(form.textContent, /só 10 tentativas de registro em 72 horas/);
    assert.match(form.textContent, /já migrou, ela ignora o PIN/);
});

await test('a refused registration shows the reason at the field and keeps the digits', async () => {
    const view = await render(waiting);
    globalThis.__INERTIA_ERRORS__ = { pin: 'O PIN não confere.' };
    try {
        await typePin(view, '048213');
        const form = pinField(view).closest('form');
        await act(async () => form.dispatchEvent(new window.Event('submit', { bubbles: true, cancelable: true })));
        const yes = [...document.querySelectorAll('dialog[open] button')].at(-1);
        await act(async () => yes.click());
    } finally {
        delete globalThis.__INERTIA_ERRORS__;
    }
    assert.equal(pinField(view).value, '048213');
    assert.equal(pinField(view).getAttribute('aria-invalid'), 'true');
    assert.equal(view.container.textContent.split('O PIN não confere.').length - 1, 1);
});

await test('the answer to a PIN stays on the page when its field is gone', async () => {
    const errors = { pin: KEEP_THE_PIN };
    const gone = await render({ ...waiting, last_error_code: 'network' }, true, { errors });
    assert.equal(pinField(gone), null);
    assert.deepEqual(alerts(gone), [KEEP_THE_PIN]);
    const quiet = await render({ ...waiting, last_error_code: 'network' });
    assert.deepEqual(alerts(quiet), []);
});

await test('after the redirect the page says that the number is registered, without a field', async () => {
    const connected = { ...waiting, status: 'connected', last_error_code: null };
    const view = await render(connected, true, { status: 'A Meta registrou o número. Guarde o PIN.' });
    const answers = [...document.querySelectorAll('[role="status"]')].filter((e) => /Guarde o PIN/.test(e.textContent));
    assert.equal(answers.length, 1);
    assert.ok(!document.querySelector('main').contains(answers[0]), 'a toast, not a line at the top of a long page');
    assert.ok(status(view).includes('Conectado'));
    assert.equal(pinField(view), null);
});
