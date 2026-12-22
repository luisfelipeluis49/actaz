// Public API screen (#221): /adm/api tokens, webhooks, deliveries and one-time secret reveals.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { act, installDom, mount } from './support/dom.mjs';
import { setPage } from './support/inertia-stub.mjs';

installDom();
const React = await import('react');
const alias = { '@inertiajs/react': 'tests/support/inertia-router-stub.mjs' };
const { default: PublicApi } = await bundle('resources/js/pages/Erp/Adm/PublicApi.tsx', 'ui-public-api', alias);
const h = React.createElement;

const NOW = Math.floor(Date.now() / 1000);
const DAY = 86_400;
const SCOPES = [
    { key: 'cases:read', label_pt: 'Processos (leitura)', description_pt: 'Listar processos.' },
    { key: 'contacts:read', label_pt: 'Contatos (leitura)', description_pt: 'Listar contatos.' },
];
const EVENTS = [
    { key: 'case.created', label_pt: 'Processo criado', description_pt: 'Novo processo.' },
    { key: 'deadline.filed', label_pt: 'Prazo protocolado', description_pt: 'Prazo protocolado.' },
];

const token = (id, extra = {}) => ({
    id,
    user_id: 7,
    name: `Token ${id}`,
    token_prefix: `actaz_pat_${id}abc`,
    scopes: ['cases:read'],
    expires_at: NOW + 30 * DAY,
    last_used_at: null,
    revoked_at: null,
    created_at: NOW - DAY,
    is_owner: true,
    ...extra,
});

const WEBHOOK = {
    id: 5,
    name: 'ERP do cliente',
    url: 'https://hooks.exemplo.com.br/actaz/entrada-muito-longa',
    events: ['case.created'],
    active: true,
    previous_secret_expires_at: NOW + 3600,
    created_at: NOW - DAY,
    updated_at: NOW - 60,
};

const delivery = (id, status, extra = {}) => ({
    id,
    webhook_id: 5,
    event_name: 'case.created',
    delivery_id: `0f8fad5b-d9cb-469f-a165-70867728950${id}`,
    status,
    attempts: status === 'failed' ? 8 : 1,
    max_attempts: 8,
    next_attempt_at: NOW,
    last_http_status: status === 'failed' ? 500 : 200,
    last_error: status === 'failed' ? 'HTTP 500\n\n  Internal   error' : null,
    delivered_at: status === 'delivered' ? NOW - 30 : null,
    created_at: NOW - 60,
    ...extra,
});

const MEMBER_AUTH = { user: { name: 'Bia' }, permissions: ['law.cases.view'], is_administrator: false };
const ADMIN_AUTH = { user: { name: 'Ana' }, permissions: ['adm.users.manage'], is_administrator: true };

const mcpProp = (extra = {}) => ({
    enabled: false,
    enabled_at: null,
    enabled_by_name: null,
    can_manage: false,
    endpoint_path: '/mcp',
    scope_key: 'mcp:read',
    read_tool_count: 28,
    ...extra,
});

function baseProps(extra = {}) {
    return {
        can_manage_webhooks: false,
        mcp: mcpProp(),
        tokens: [token(1), token(2, { revoked_at: NOW - 10 }), token(3, { expires_at: NOW - DAY })],
        available_scopes: SCOPES,
        webhooks: [],
        available_events: EVENTS,
        recent_deliveries: [],
        revealed_token: null,
        revealed_webhook_secret: null,
        ...extra,
    };
}

const adminProps = (extra = {}) =>
    baseProps({
        can_manage_webhooks: true,
        tokens: [token(1), token(4, { is_owner: false, user_id: 9, name: 'Token alheio' })],
        webhooks: [WEBHOOK],
        recent_deliveries: [delivery(1, 'failed'), delivery(2, 'pending'), delivery(3, 'delivered')],
        ...extra,
    });

async function render(props, auth = MEMBER_AUTH, pageProps = {}) {
    installDom();
    setPage({ url: '/adm/api', props: { auth, ...pageProps } });
    return mount(h(PublicApi, props));
}

const calls = () => globalThis.__INERTIA_CALLS__.filter(([method]) => method !== 'visit');
const $ = (root, selector) => root.querySelector(selector);
const $$ = (root, selector) => [...root.querySelectorAll(selector)];
const openDialog = () => document.querySelector('dialog[open]');

function typeInto(input, value) {
    input.focus();
    Reflect.set(window.HTMLInputElement.prototype, 'value', value, input);
    input.dispatchEvent(new window.Event('input', { bubbles: true }));
}

/** The server's answer as the router gives it: the outcome, then always `onFinish`. */
function answer(outcome, errors) {
    globalThis.__INERTIA_OPTIONS__[outcome](errors);
    globalThis.__INERTIA_OPTIONS__.onFinish?.();
}

async function clickAction(root, action) {
    await act(() => $(root, `[data-action="${action}"]`).click());
}

await test('nav: /adm/api is offered to every active member, without permission or admin gating', async () => {
    const view = await render(baseProps());
    const hrefs = $$(view.container, '[data-shell="sidebar"] nav a').map((a) => a.getAttribute('href'));
    assert.ok(hrefs.includes('/adm/api'));
    const current = $(view.container, '[data-shell="sidebar"] a[aria-current="page"]');
    assert.equal(current?.getAttribute('href'), '/adm/api');
});

await test('member: PATs visible, webhooks hidden, statuses and actions follow the token state', async () => {
    const view = await render(baseProps());
    assert.ok($(view.container, '[data-section="tokens"]'));
    assert.equal($(view.container, '[data-section="webhooks"]'), null, 'webhooks need can_manage_webhooks');
    assert.equal($(view.container, '[data-section="deliveries"]'), null);
    const status = (id) => $(view.container, `[data-token-id="${id}"] [data-status]`).textContent;
    assert.equal(status(1), 'Ativo');
    assert.equal(status(2), 'Revogado');
    assert.equal(status(3), 'Expirado');
    const row1 = $(view.container, '[data-token-id="1"]');
    assert.ok($(row1, '[data-action="rotate"]') && $(row1, '[data-action="revoke"]'));
    assert.equal($(view.container, '[data-token-id="2"] button'), null, 'revoked tokens have no actions');
    assert.ok(!view.container.textContent.includes('Outro membro'), 'no owner badge for members');
    assert.match(row1.textContent, /\d{2}\/\d{2}\/\d{4} \d{2}:\d{2}/, 'dd/MM/yyyy HH:mm');
    assert.ok(row1.textContent.includes('Nunca'), 'never used');
});

await test('admin: webhooks, grace badge and deliveries render; rotate only on own tokens', async () => {
    const view = await render(adminProps(), ADMIN_AUTH);
    assert.ok($(view.container, '[data-section="webhooks"]'));
    const other = $(view.container, '[data-token-id="4"]');
    assert.ok(other.textContent.includes('Outro membro'));
    assert.equal($(other, '[data-action="rotate"]'), null, 'cannot rotate another member token');
    assert.ok($(other, '[data-action="revoke"]'), 'administrators may revoke');
    assert.ok($(view.container, '[data-token-id="1"]').textContent.includes('Seu token'));
    const card = $(view.container, '[data-webhook-id="5"]');
    assert.ok($(card, '[data-grace]').textContent.startsWith('Assinatura dupla até'));
    assert.equal($(card, '[data-status]').textContent, 'Ativo');
    const rows = $$(view.container, '[data-delivery-id]');
    assert.equal(rows.length, 3);
    const labels = rows.map((r) => $(r, '[data-status]').textContent);
    assert.deepEqual(labels, ['Falhou', 'Pendente', 'Entregue']);
    assert.ok(rows[0].textContent.includes('ERP do cliente'), 'webhook name lookup');
    assert.ok(rows[0].textContent.includes('8/8'));
    assert.ok(rows[0].textContent.includes('HTTP 500 Internal error'), 'error is flattened');
    assert.ok(!rows[0].textContent.includes('0f8fad5b-d9cb'), 'delivery id is shortened');
    assert.equal($(rows[1], '[data-action="redeliver"]'), null, 'pending deliveries cannot be resent');
    assert.ok($(rows[2], '[data-action="redeliver"]'));
});

await test('flash status and token errors are announced', async () => {
    const view = await render(baseProps(), MEMBER_AUTH, {
        status: 'Token revogado com sucesso.',
        errors: { token: 'Não é possível rotacionar um token revogado.' },
    });
    assert.equal($(view.container, '[role="status"]').textContent, 'Token revogado com sucesso.');
    assert.ok($$(view.container, '[role="alert"]').some((n) => n.textContent.includes('Não é possível rotacionar')));
});

await test('reveal: token and webhook secrets show once, copy with live feedback, and hide', async () => {
    let copied = null;
    const props = adminProps({ revealed_token: 'actaz_pat_SECRET', revealed_webhook_secret: 'whsec_XYZ' });
    const view = await render(props);
    Object.defineProperty(window.navigator, 'clipboard', {
        value: { writeText: async (v) => (copied = v) },
        configurable: true,
    });
    const tokenBox = $(view.container, '[data-reveal="token"]');
    assert.equal($(tokenBox, '[data-secret]').textContent, 'actaz_pat_SECRET');
    assert.ok(
        tokenBox.textContent.includes('Este segredo só é exibido uma única vez. Copie e guarde em local seguro.'),
    );
    const live = $(tokenBox, '[role="status"]');
    assert.equal(live.getAttribute('aria-live'), 'polite');
    assert.equal(live.textContent, '', 'live region mounted empty');
    await clickAction(tokenBox, 'copy');
    assert.equal(copied, 'actaz_pat_SECRET');
    assert.equal(live.textContent, 'Copiado!');
    await view.rerender(h(PublicApi, { ...props, revealed_token: 'actaz_pat_OTHER' }));
    const fresh = $(view.container, '[data-reveal="token"]');
    assert.equal($(fresh, '[data-secret]').textContent, 'actaz_pat_OTHER');
    assert.equal($(fresh, '[role="status"]').textContent, '', 'a new secret never inherits "Copiado!"');
    await clickAction(fresh, 'hide');
    assert.equal($(view.container, '[data-reveal="token"]'), null);
    const webhookBox = $(view.container, '[data-reveal="webhook"]');
    assert.equal($(webhookBox, '[data-secret]').textContent, 'whsec_XYZ');
    Object.defineProperty(window.navigator, 'clipboard', { value: undefined, configurable: true });
    await clickAction(webhookBox, 'copy');
    assert.ok($(webhookBox, '[role="status"]').textContent.startsWith('Não foi possível copiar'));
    await clickAction(webhookBox, 'hide');
    assert.equal($(view.container, '[data-reveal="webhook"]'), null);
});

await test('create PAT: client validation, then exactly name, scopes and numeric expires_in_days', async () => {
    const view = await render(baseProps());
    const form = $(view.container, '[data-form="token"]');
    await act(() => form.requestSubmit());
    assert.equal(calls().length, 0, 'invalid form is not sent');
    assert.ok(form.textContent.includes('Informe um nome para o token.'));
    assert.ok(form.textContent.includes('Selecione ao menos um escopo para o token.'));
    await act(() => typeInto($(form, 'input[name="name"]'), '  Integração BI  '));
    await act(() => $(form, 'input[value="contacts:read"]').click());
    await act(() => $(form, 'input[value="cases:read"]').click());
    await act(() => typeInto($(form, 'input[name="expires_in_days"]'), '30'));
    await act(() => form.requestSubmit());
    assert.deepEqual(calls(), [
        [
            'post',
            '/adm/api/tokens',
            { name: 'Integração BI', scopes: ['cases:read', 'contacts:read'], expires_in_days: 30 },
        ],
    ]);
    await act(() => answer('onError', { expires_in_days: 'Erro do servidor.' }));
    assert.ok(form.textContent.includes('Erro do servidor.'), 'server errors show inline');
});

await test('create PAT: empty available_scopes explains why and disables submit', async () => {
    const view = await render(baseProps({ available_scopes: [] }));
    const form = $(view.container, '[data-form="token"]');
    assert.ok(form.textContent.includes('Seu perfil não possui permissões'));
    assert.equal($(form, 'button[type="submit"]').disabled, true);
});

await test('rotate and revoke PAT go through a confirmation dialog', async () => {
    const view = await render(baseProps());
    const row = $(view.container, '[data-token-id="1"]');
    await clickAction(row, 'rotate');
    assert.ok(openDialog().textContent.includes('revogado imediatamente'));
    assert.equal(calls().length, 0, 'nothing sent before confirming');
    await clickAction(openDialog(), 'confirm');
    assert.deepEqual(calls().at(-1), ['post', '/adm/api/tokens/1/rotate', {}]);
    await act(() => answer('onSuccess'));
    assert.equal(openDialog(), null, 'dialog closes on success');
    await clickAction(row, 'revoke');
    assert.equal(openDialog().querySelector('h2, [id$="-title"]').textContent.trim(), 'Revogar token?');
    await clickAction(openDialog(), 'confirm');
    assert.deepEqual(calls().at(-1), ['delete', '/adm/api/tokens/1', undefined]);
});

await test('webhook: create, edit (PATCH with active), rotate secret, delete and redeliver payloads', async () => {
    const view = await render(adminProps(), ADMIN_AUTH);
    const create = $(view.container, '[data-form="webhook"]');
    await act(() => typeInto($(create, 'input[name="name"]'), 'Novo'));
    await act(() => typeInto($(create, 'input[name="url"]'), 'https://exemplo.com/h'));
    await act(() => $(create, 'input[value="deadline.filed"]').click());
    await act(() => create.requestSubmit());
    assert.deepEqual(calls().at(-1), [
        'post',
        '/adm/api/webhooks',
        { name: 'Novo', url: 'https://exemplo.com/h', events: ['deadline.filed'] },
    ]);
    const card = $(view.container, '[data-webhook-id="5"]');
    await clickAction(card, 'edit');
    const edit = openDialog().querySelector('[data-form="webhook-edit"]');
    await act(() => $(edit, 'input[name="active"]').click());
    await act(() => edit.requestSubmit());
    assert.deepEqual(calls().at(-1), [
        'patch',
        '/adm/api/webhooks/5',
        { name: WEBHOOK.name, url: WEBHOOK.url, events: ['case.created'], active: false },
    ]);
    await act(() => answer('onSuccess'));
    await clickAction(card, 'rotate-secret');
    assert.ok(openDialog().textContent.includes('24 horas'));
    await clickAction(openDialog(), 'confirm');
    assert.deepEqual(calls().at(-1), ['post', '/adm/api/webhooks/5/rotate-secret', {}]);
    await act(() => answer('onSuccess'));
    await clickAction(card, 'remove');
    await clickAction(openDialog(), 'confirm');
    assert.deepEqual(calls().at(-1), ['delete', '/adm/api/webhooks/5', undefined]);
    await clickAction($(view.container, '[data-delivery-id="1"]'), 'redeliver');
    assert.deepEqual(calls().at(-1), ['post', '/adm/api/webhooks/5/deliveries/1/redeliver', {}]);
});

await test('reveal: the banner heading takes focus when a new secret arrives', async () => {
    const props = adminProps({ revealed_token: 'actaz_pat_ONE' });
    const view = await render(props, ADMIN_AUTH);
    const heading = () => $(view.container, '[data-reveal="token"] h2');
    assert.equal(heading().getAttribute('tabindex'), '-1');
    assert.equal(document.activeElement, heading(), 'focus lands on the one-time secret');
    await act(() => $(view.container, 'button[data-action="copy"]').focus());
    await view.rerender(h(PublicApi, { ...props, revealed_token: 'actaz_pat_TWO' }));
    assert.equal(document.activeElement, heading(), 'a rotated secret takes focus again');
});

await test('webhook confirm dialog shows failed rotate-secret and delete errors, cleared on close', async () => {
    const view = await render(adminProps(), ADMIN_AUTH);
    const card = $(view.container, '[data-webhook-id="5"]');
    await clickAction(card, 'rotate-secret');
    await clickAction(openDialog(), 'confirm');
    await act(() => answer('onError', { webhook: 'Falha ao rotacionar o segredo.' }));
    assert.equal($(openDialog(), '[role="alert"]').textContent, 'Falha ao rotacionar o segredo.');
    assert.ok(openDialog(), 'dialog stays open on failure');
    await act(() => $(openDialog(), '[data-autofocus]').click());
    assert.equal(openDialog(), null);
    await clickAction(card, 'remove');
    assert.equal($(openDialog(), '[role="alert"]'), null, 'errors are cleared on close');
    await clickAction(openDialog(), 'confirm');
    await act(() => answer('onError', { webhook: 'Falha ao excluir.' }));
    assert.equal($(openDialog(), '[role="alert"]').textContent, 'Falha ao excluir.');
});

await test('deliveries: a rejected redeliver surfaces an alert above the table', async () => {
    const view = await render(adminProps(), ADMIN_AUTH);
    const section = $(view.container, '[data-section="deliveries"]');
    assert.equal($(section, '[data-delivery-error]'), null);
    await clickAction($(view.container, '[data-delivery-id="1"]'), 'redeliver');
    await act(() => answer('onError', { delivery: 'Entrega pendente não pode ser reenviada.' }));
    const alert = $(section, '[role="alert"][data-delivery-error]');
    assert.equal(alert.textContent, 'Entrega pendente não pode ser reenviada.');
});

await test('webhook create rejects non-HTTPS URLs before sending', async () => {
    const view = await render(adminProps(), ADMIN_AUTH);
    const create = $(view.container, '[data-form="webhook"]');
    await act(() => typeInto($(create, 'input[name="name"]'), 'Novo'));
    await act(() => typeInto($(create, 'input[name="url"]'), 'http://exemplo.com'));
    await act(() => create.requestSubmit());
    assert.equal(calls().length, 0);
    assert.ok(create.textContent.includes('https://'));
});

const MCP_ON = { enabled: true, enabled_at: 1_798_000_200, enabled_by_name: 'Ana Souza' };
const mcpPage = (mcp) => adminProps({ mcp: mcpProp({ can_manage: true, ...mcp }) });
const mcpSection = (view) => $(view.container, '[data-section="mcp"]');
const pressLabel = (root, label) =>
    act(() =>
        $$(root, 'button')
            .find((b) => b.textContent.trim() === label)
            .click(),
    );

await test('mcp disabled: LGPD warning, acknowledgement gates enabling, single POST with both keys', async () => {
    const view = await render(mcpPage(), ADMIN_AUTH);
    const section = mcpSection(view);
    const notice = $(section, '[data-mcp-lgpd]').textContent;
    for (const phrase of ['Claude Desktop', 'redação de PII', 'mcp:read', 'art. 189 do CPC', 'identificadores']) {
        assert.ok(notice.includes(phrase), phrase);
    }
    assert.ok(section.textContent.includes('Desativado'));
    assert.ok(section.textContent.includes('POST /mcp'));
    assert.ok(section.textContent.includes('28 ferramentas somente leitura'));
    assert.ok(!section.textContent.includes('Ativado por'));
    const form = $(section, '[data-form="mcp-enable"]');
    assert.equal($(form, 'button[type="submit"]').disabled, true);
    await act(() => form.requestSubmit());
    assert.equal(calls().length, 0, 'not sent without acknowledgement');
    await act(() => $(form, 'input[type="checkbox"]').click());
    assert.equal($(form, 'button[type="submit"]').disabled, false);
    await act(() => form.requestSubmit());
    await act(() => form.requestSubmit());
    assert.deepEqual(calls(), [['post', '/adm/api/mcp', { enabled: true, acknowledged: true }]]);
});

await test('mcp: a server acknowledgement error is announced and linked to the checkbox', async () => {
    const view = await render(mcpPage(), ADMIN_AUTH);
    const form = $(mcpSection(view), '[data-form="mcp-enable"]');
    const box = $(form, 'input[type="checkbox"]');
    await act(() => box.click());
    await act(() => form.requestSubmit());
    await act(() => answer('onError', { acknowledged: 'Confirme a ciência.' }));
    const alert = $(form, '[role="alert"]');
    assert.equal(alert.textContent, 'Confirme a ciência.');
    assert.equal(box.getAttribute('aria-describedby'), alert.id);
    assert.equal(box.getAttribute('aria-invalid'), 'true');
    await act(() => box.click());
    assert.ok(!$(form, '[role="alert"]'), 'changing the answer clears the error');
});

await test('mcp enabled: metadata shown, disabling asks first and posts once confirmed', async () => {
    const view = await render(mcpPage(MCP_ON), ADMIN_AUTH);
    const section = mcpSection(view);
    for (const phrase of ['Ativo', 'Ana Souza', '23/12/2026 01:30']) {
        assert.ok(section.textContent.includes(phrase), phrase);
    }
    assert.ok($(section, '[data-mcp-lgpd]'), 'the warning stays while active');
    await pressLabel(section, 'Desativar servidor MCP');
    assert.ok(openDialog().textContent.includes('Desativar o servidor MCP?'));
    await pressLabel(openDialog(), 'Cancelar');
    assert.equal(calls().length, 0, 'cancel sends nothing');
    await pressLabel(section, 'Desativar servidor MCP');
    await pressLabel(openDialog(), 'Desativar servidor MCP');
    assert.deepEqual(calls(), [['post', '/adm/api/mcp', { enabled: false, acknowledged: false }]]);
});

await test('mcp: the acknowledgement is unchecked again after the state changes', async () => {
    const view = await render(mcpPage(), ADMIN_AUTH);
    await act(() => $(mcpSection(view), 'input[type="checkbox"]').click());
    await view.rerender(h(PublicApi, mcpPage(MCP_ON)));
    await view.rerender(h(PublicApi, mcpPage()));
    assert.equal($(mcpSection(view), 'input[type="checkbox"]').checked, false);
});

await test('mcp: members see status and disclosure but no controls', async () => {
    for (const mcp of [mcpProp(), mcpProp(MCP_ON)]) {
        const view = await render(baseProps({ mcp }));
        const section = mcpSection(view);
        assert.ok($(section, '[data-mcp-lgpd]'));
        assert.ok(section.textContent.includes('Somente administradores do escritório'));
        assert.equal($$(section, 'button, input').length, 0);
    }
});

await test('mcp:read scope renders in the token form and table', async () => {
    const scope = { key: 'mcp:read', label_pt: 'Servidor MCP (somente leitura)', description_pt: 'Clientes de IA.' };
    const view = await render(baseProps({ available_scopes: [scope], tokens: [token(1, { scopes: ['mcp:read'] })] }));
    const form = $(view.container, '[data-form="token"]');
    assert.ok($(form, 'input[value="mcp:read"]'));
    assert.ok(form.textContent.includes('Servidor MCP (somente leitura)'));
    assert.ok($(view.container, '[data-token-id="1"]').textContent.includes('mcp:read'));
});

const FILES = [
    'resources/js/pages/Erp/Adm/PublicApi.tsx',
    'resources/js/i18n/publicApi.ts',
    'resources/js/layouts/erp/nav.ts',
    ...[
        'ChoiceGroup.tsx',
        'ConfirmDialog.tsx',
        'DeliveriesTable.tsx',
        'McpSection.tsx',
        'SecretReveal.tsx',
        'TokenCreateForm.tsx',
        'TokensTable.tsx',
        'types.ts',
        'useSubmit.ts',
        'WebhookCreateForm.tsx',
        'WebhookEditDialog.tsx',
        'WebhookFields.tsx',
        'WebhooksList.tsx',
    ].map((f) => `resources/js/components/adm/public-api/${f}`),
];

const PALETTE =
    /\b(?:slate|gray|zinc|neutral|stone|red|orange|amber|yellow|lime|green|emerald|teal|cyan|sky|blue|indigo|violet|purple|fuchsia|pink|rose)-\d{2,3}\b|\b(?:bg|text|border)-(?:white|black)\b|\[#[0-9a-f]{3,8}\]|['"]#[0-9a-f]{3,8}['"]/i;

await test('static scan: added files use semantic tokens only (no slate-*, raw palette, white/black)', () => {
    for (const file of FILES) {
        const source = readFileSync(new URL(`../${file}`, import.meta.url), 'utf8');
        assert.doesNotMatch(source, PALETTE, file);
    }
    assert.match('bg-slate-100', PALETTE, 'the scan catches slate-*');
    assert.match('text-white', PALETTE, 'the scan catches text-white');
    assert.match('bg-[#ffffff]', PALETTE, 'the scan catches arbitrary hex colors');
});
