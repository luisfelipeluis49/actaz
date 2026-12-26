// Notifications UI (#101): top-bar bell popover, command-menu entry and the inbox/preferences page.
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { test } from 'node:test';

import { bundle, readRepoFile } from './support/bundle.mjs';
import { act, installDom, key, mount } from './support/dom.mjs';
import { setPage } from './support/inertia-stub.mjs';

installDom();
const React = await import('react');
const alias = { '@inertiajs/react': 'tests/support/inertia-stub.mjs' };
const { default: ErpLayout } = await bundle('resources/js/layouts/ErpLayout.tsx', 'ui-notif-erp', alias);
const { default: Inbox } = await bundle('resources/js/pages/Erp/Notifications/Index.tsx', 'ui-notif-inbox', alias);
const helpers = await bundle('resources/js/i18n/notifications.ts', 'ui-notif-i18n');
const outbox = await bundle('resources/js/components/notifications/OutboxFailuresCard.tsx', 'ui-notif-outbox', alias);
const h = React.createElement;

const AUTH = { user: { name: 'Ana Souza', email: 'ana@escritorio.test' }, permissions: [], is_administrator: false };

const note = (id, extra = {}) => ({
    id,
    firm_id: 1,
    user_id: 7,
    kind: 'deadline_fatal_reminder',
    title: `Prazo fatal ${id}`,
    body: 'O prazo fatal do processo 0001234-56.2026.8.26.0100 vence em 2 dias.',
    link_url: `/erp/law/prazos/${id}`,
    read_at: null,
    created_at: '2026-12-19T12:00:00Z',
    ...extra,
});

async function renderShell(props = {}) {
    installDom();
    setPage({ url: '/erp', props: { auth: AUTH, ...props } });
    return mount(h(ErpLayout, { title: 'Painel' }, h('p', null, 'Corpo')));
}

const bell = () => document.querySelector('[data-shell="notifications-button"]');
const buttonByText = (root, text) => [...root.querySelectorAll('button')].find((b) => b.textContent.trim() === text);

await test('bell: no props means no badge, plain name, and no router calls on mount', async () => {
    await renderShell();
    assert.equal(bell().getAttribute('aria-label'), 'Notificações');
    assert.equal(bell().parentElement.querySelector('[data-bell="badge"]'), null);
    assert.equal(bell().getAttribute('aria-expanded'), 'false');
    assert.deepEqual(globalThis.__INERTIA_CALLS__, []);
});

await test('bell: badge and accessible name reflect the unread count (99+ cap, pt-BR plural)', async () => {
    await renderShell({ notifications: [note(1)], unread_notifications_count: 1 });
    assert.equal(bell().getAttribute('aria-label'), 'Notificações (1 não lida)');
    await renderShell({ notifications: [note(1), note(2), note(3)], unread_notifications_count: 3 });
    const badge = bell().parentElement.querySelector('[data-bell="badge"]');
    assert.equal(bell().getAttribute('aria-label'), 'Notificações (3 não lidas)');
    assert.equal(badge.textContent, '3');
    assert.equal(badge.getAttribute('aria-hidden'), 'true', 'count is not read twice');
    await renderShell({ notifications: [note(1)], unread_notifications_count: 250 });
    assert.equal(bell().parentElement.querySelector('[data-bell="badge"]').textContent, '99+');
    assert.equal(bell().getAttribute('aria-label'), 'Notificações (250 não lidas)');
});

await test('bell: popover lists unread items on a solid body inside glass chrome', async () => {
    const items = [note(1), note(2, { kind: 'hearing_reminder', link_url: 'javascript:alert(1)', body: null })];
    await renderShell({ notifications: items, unread_notifications_count: 2 });
    await act(() => bell().click());
    const panel = document.getElementById(bell().getAttribute('aria-controls'));
    assert.equal(bell().getAttribute('aria-expanded'), 'true');
    assert.equal(panel.getAttribute('role'), 'dialog');
    assert.equal(panel.dataset.glass, 'frosted', 'popover frame is glass chrome');
    assert.ok(panel.contains(document.activeElement), 'focus moves into the panel');
    const body = panel.querySelector('[data-bell="body"]');
    assert.match(body.className, /\bbg-surface\b/, 'all text sits on one solid body inside the glass frame');
    const list = body.querySelector('ul[aria-label="Notificações não lidas"]');
    assert.equal(list.querySelector('[data-glass]'), null);
    const rows = list.querySelectorAll('li');
    assert.equal(rows.length, 2);
    assert.match(rows[0].textContent, /Prazo fatal/);
    assert.equal(rows[0].querySelector('a').getAttribute('href'), '/erp/law/prazos/1');
    assert.match(rows[1].textContent, /Audiência/);
    assert.equal(rows[1].querySelector('a'), null, 'unsafe link_url is not rendered as a link');
    assert.ok(panel.querySelector('a[href="/erp/notificacoes"]').textContent.includes('Ver todas as notificações'));
    assert.match(panel.querySelector('[data-bell="count"]').textContent, /2 não lidas/);
    await act(() => key(panel, 'Escape'));
    assert.equal(bell().getAttribute('aria-expanded'), 'false');
    assert.equal(document.activeElement, bell(), 'Escape returns focus to the bell');
});

await test('bell: mark one and mark all POST to the backend', async () => {
    await renderShell({ notifications: [note(5)], unread_notifications_count: 1 });
    await act(() => bell().click());
    const panel = document.getElementById(bell().getAttribute('aria-controls'));
    const one = panel.querySelector('button[aria-label="Marcar como lida: Prazo fatal 5"]');
    assert.equal(one.textContent, 'Marcar como lida');
    await act(() => one.click());
    assert.equal(document.activeElement, panel.querySelector('h2'), 'focus stays in the panel');
    await act(() => buttonByText(panel, 'Marcar todas').click());
    assert.equal(document.activeElement, panel.querySelector('h2'), 'mark-all keeps focus in the panel');
    assert.deepEqual(globalThis.__INERTIA_CALLS__, [
        ['post', '/erp/notificacoes/5/ler'],
        ['post', '/erp/notificacoes/ler-todas'],
    ]);
});

await test('bell: empty state and no mark-all button when nothing is unread', async () => {
    await renderShell({ notifications: [], unread_notifications_count: 0 });
    await act(() => bell().click());
    const panel = document.getElementById(bell().getAttribute('aria-controls'));
    assert.match(panel.textContent, /Nenhuma notificação não lida\./);
    assert.equal(buttonByText(panel, 'Marcar todas'), undefined);
});

await test('command menu offers "Notificações" as a quick action', async () => {
    await renderShell();
    await act(() => document.querySelector('[data-shell="search-button"]').click());
    const option = [...document.querySelectorAll('[role="option"]')].find((o) =>
        o.textContent.startsWith('Notificações'),
    );
    assert.ok(option, 'quick action present');
    await act(() => option.click());
    assert.deepEqual(globalThis.__INERTIA_CALLS__, [['visit', '/erp/notificacoes']]);
});

await test('top bar: bell is in the end group and the Menu text hides visually below sm', async () => {
    const view = await renderShell();
    const bar = view.container.querySelector('header[data-shell="topbar"]');
    const end = [...bar.children].slice(-2);
    assert.ok(
        end.some((child) => child.contains(bell())),
        'the bell sits in the end group, beside the primary action',
    );
    const menu = bar.querySelector('[data-shell="menu-button"]');
    assert.match(menu.querySelector('span').className, /max-sm:sr-only/);
    assert.equal(menu.textContent.trim(), 'Menu', 'accessible name kept');
});

const PREFERENCES = {
    delivery_mode: 'email',
    deadline_soft_lead_days: 3,
    deadline_fatal_lead_days: 2,
    hearing_lead_hours: 24,
    notify_publication_reviews: true,
    notify_stagnation_alerts: true,
    notify_deadline_workflow: true,
    notify_deadline_reminders: true,
    notify_calendar_proposals: false,
    notify_hearings: true,
    notify_client_activity: true,
};

function inboxProps(extra = {}) {
    return {
        notifications: {
            items: [note(1), note(2, { read_at: '2026-12-19T13:00:00Z' })],
            page: 1,
            per_page: 25,
            total: 2,
            has_more: false,
        },
        unread_count: 1,
        filter: 'all',
        preferences: PREFERENCES,
        outbox_recent_failures: [],
        ...extra,
    };
}

async function renderInbox(props = inboxProps(), pageProps = {}) {
    installDom();
    setPage({ url: '/erp/notificacoes', props: { auth: AUTH, ...pageProps } });
    return mount(h(Inbox, props));
}

await test('inbox: header, filter bar, unread indicator and mark-read actions', async () => {
    const view = await renderInbox(inboxProps(), { status: 'Preferências de notificação atualizadas.' });
    const main = view.container.querySelector('main');
    assert.equal(main.querySelector('h1').textContent, 'Notificações');
    const said = [...document.querySelectorAll('[role="status"]')].filter((e) => /atualizadas/.test(e.textContent));
    assert.equal(said.length, 1);
    assert.ok(!main.contains(said[0]), 'a toast, not a line at the top of the page');
    assert.match(main.querySelector('[data-inbox="unread-badge"]').textContent, /1 não lida/);
    const filters = main.querySelector('nav[aria-label="Filtrar notificações"]');
    assert.equal(filters.querySelector('a[aria-current="page"]').textContent, 'Todas');
    assert.equal(filters.querySelector('a[href="/erp/notificacoes?filter=unread"]').textContent, 'Não lidas');
    const unread = main.querySelector('li[data-notification-id="1"]');
    const read = main.querySelector('li[data-notification-id="2"]');
    assert.equal(unread.dataset.unread, 'true');
    assert.match(unread.textContent, /Não lida\./);
    assert.equal(read.dataset.unread, 'false');
    assert.equal(read.querySelector('button'), null, 'read items have no mark-read button');
    assert.equal(main.querySelector('[data-glass]'), null, 'no glass inside the content');
    await act(() => unread.querySelector('button').click());
    assert.equal(document.activeElement, main.querySelector('#inbox-title'), 'mark-one focuses inbox title');
    await act(() => buttonByText(main, 'Marcar todas como lidas').click());
    assert.equal(document.activeElement, main.querySelector('#inbox-title'), 'mark-all focuses inbox title');
    assert.deepEqual(globalThis.__INERTIA_CALLS__, [
        ['post', '/erp/notificacoes/1/ler'],
        ['post', '/erp/notificacoes/ler-todas'],
    ]);
    assert.equal(main.querySelector('nav[aria-label="Paginação das notificações"]'), null);
});

await test('inbox: unread filter, empty state and pagination keep the filter', async () => {
    const empty = await renderInbox(
        inboxProps({
            filter: 'unread',
            unread_count: 0,
            notifications: { items: [], page: 1, per_page: 25, total: 0, has_more: false },
        }),
    );
    const main = empty.container.querySelector('main');
    assert.equal(
        main.querySelector('nav[aria-label="Filtrar notificações"] a[aria-current="page"]').textContent,
        'Não lidas',
    );
    assert.match(main.textContent, /Nenhuma notificação não lida\./);
    assert.equal(buttonByText(main, 'Marcar todas como lidas'), undefined);
    const paged = await renderInbox(
        inboxProps({
            filter: 'unread',
            notifications: { items: [note(9)], page: 2, per_page: 25, total: 60, has_more: true },
        }),
    );
    const pager = paged.container.querySelector('nav[aria-label="Paginação das notificações"]');
    assert.equal(pager.querySelector('a[rel="prev"]').getAttribute('href'), '/erp/notificacoes?filter=unread');
    assert.equal(pager.querySelector('a[rel="next"]').getAttribute('href'), '/erp/notificacoes?filter=unread&page=3');
});

await test('inbox: preferences form sends numbers and booleans with PUT', async () => {
    const view = await renderInbox();
    const form = view.container.querySelector('form[data-form="preferences"]');
    const radios = [...form.querySelectorAll('input[type="radio"]')];
    assert.deepEqual(
        radios.map((r) => r.closest('label').textContent.split('Avisos')[0].split('Cada')[0].split('Um único')[0]),
        ['Somente no aplicativo', 'E-mail imediato', 'Resumo diário por e-mail'],
    );
    assert.equal(form.querySelectorAll('input[type="checkbox"]').length, 7);
    assert.equal(form.querySelector('legend').textContent, 'Como receber');
    const soft = form.querySelector('input[name="deadline_soft_lead_days"]');
    assert.equal(form.querySelector(`label[for="${soft.id}"]`).textContent.includes('prazo interno'), true);
    assert.equal(soft.getAttribute('max'), '30');
    assert.equal(form.querySelector('input[name="hearing_lead_hours"]').getAttribute('max'), '168');
    await act(() => radios[2].click());
    await act(() => form.querySelector('input[name="notify_calendar_proposals"]').click());
    assert.equal(form.querySelector('button[type="submit"]').textContent.trim(), 'Salvar preferências');
    await act(() => form.dispatchEvent(new window.Event('submit', { bubbles: true, cancelable: true })));
    const [[method, url, payload]] = globalThis.__INERTIA_CALLS__;
    assert.equal(method, 'put');
    assert.equal(url, '/erp/notificacoes/preferencias');
    assert.deepEqual(payload, { ...PREFERENCES, delivery_mode: 'daily_digest', notify_calendar_proposals: true });
    assert.equal(typeof payload.hearing_lead_hours, 'number');
});

await test('inbox: validation errors render inline and mark the field invalid', async () => {
    globalThis.__INERTIA_FORM_ERRORS__ = { deadline_fatal_lead_days: 'Use entre 1 e 30 dias.' };
    try {
        const view = await renderInbox();
        const input = view.container.querySelector('input[name="deadline_fatal_lead_days"]');
        assert.equal(input.getAttribute('aria-invalid'), 'true');
        const describedBy = input.getAttribute('aria-describedby').split(' ');
        assert.equal(document.getElementById(describedBy[0]).textContent, 'Use entre 1 e 30 dias.');
    } finally {
        delete globalThis.__INERTIA_FORM_ERRORS__;
    }
});

await test('inbox: outbox failures table with pt-BR labels and sanitized errors', async () => {
    const failures = [
        {
            id: 1,
            category: 'notification_digest',
            status: 'failed',
            attempts: 5,
            max_attempts: 5,
            last_error: 'SMTP 550 mailbox ana@escritorio.test unavailable',
            updated_at: '2026-12-19T15:30:00Z',
        },
    ];
    const none = await renderInbox();
    assert.equal(none.container.querySelector('#outbox-title'), null, 'hidden without failures');
    const view = await renderInbox(inboxProps({ outbox_recent_failures: failures }));
    const table = view.container.querySelector('#outbox-title').closest('section').querySelector('table');
    const cells = [...table.querySelectorAll('tbody td')].map((td) => td.textContent);
    assert.deepEqual(cells, [
        'Resumo diário',
        'Falhou',
        '5/5',
        'SMTP 550 mailbox [e-mail oculto] unavailable',
        '19/12/2026 12:30',
    ]);
    assert.equal(outbox.sanitizeError('x'.repeat(400)).length, 160);
    assert.equal(outbox.sanitizeError(null), '—');
});

await test('helpers: safe links, timestamps and relative time', () => {
    assert.equal(helpers.safeLink('/erp/x'), '/erp/x');
    for (const bad of [
        '//evil.test',
        'javascript:alert(1)',
        'https://evil.test',
        '/\\evil.test',
        '/\t/x',
        '/%09/x',
        '/\\x',
        '/ /x',
        null,
        '',
    ]) {
        assert.equal(helpers.safeLink(bad), null, String(bad));
    }
    assert.equal(helpers.formatDateTimeBR('2026-12-19T17:41:00Z'), '19/12/2026 14:41');
    assert.equal(helpers.formatDateTimeBR(1797702060), helpers.formatDateTimeBR(1797702060000), 'seconds or ms');
    assert.equal(helpers.formatDateTimeBR(null), '—');
    const now = new Date('2026-12-19T18:00:00Z');
    assert.equal(helpers.relativeTimeBR('2026-12-19T17:59:30Z', now), 'agora');
    assert.equal(helpers.relativeTimeBR('2026-12-19T17:55:00Z', now), 'há 5 min');
    assert.equal(helpers.relativeTimeBR('2026-12-19T15:00:00Z', now), 'há 3 h');
    assert.equal(helpers.relativeTimeBR('2026-12-18T12:00:00Z', now), 'há 1 dia');
    assert.equal(helpers.notificationKindLabel('unknown_kind'), 'Aviso');
    assert.equal(helpers.badgeCount(100), '99+');
});

await test('no raw palette colors in the notification UI', async () => {
    const files = [
        'resources/js/layouts/erp/NotificationBell.tsx',
        'resources/js/components/notifications/NotificationInbox.tsx',
        'resources/js/components/notifications/PreferencesCard.tsx',
        'resources/js/components/notifications/OutboxFailuresCard.tsx',
        'resources/js/pages/Erp/Notifications/Index.tsx',
    ];
    for (const file of files) {
        const source = await readFile(readRepoFile(file), 'utf8');
        assert.doesNotMatch(source, /\b(slate|gray|zinc|neutral|stone|blue|red|green|amber|yellow)-\d{2,3}\b/, file);
        assert.doesNotMatch(source, /\b(bg|text)-(white|black)\b/, file);
    }
});
