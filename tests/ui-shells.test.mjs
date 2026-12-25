// App shells (#208, #95): ErpLayout and PortalLayout on the design-system primitives.
import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { act, installDom, key, mount } from './support/dom.mjs';
import { setPage } from './support/inertia-stub.mjs';

installDom();
const React = await import('react');
const alias = { '@inertiajs/react': 'tests/support/inertia-stub.mjs' };
const { default: ErpLayout } = await bundle('resources/js/layouts/ErpLayout.tsx', 'ui-shell-erp', alias);
const { default: PortalLayout } = await bundle('resources/js/layouts/PortalLayout.tsx', 'ui-shell-portal', alias);
const h = React.createElement;

const LIMITED_AUTH = {
    user: { name: 'Ana Souza', email: 'ana@escritorio.test' },
    permissions: ['crm.contacts.view'],
    can_receive_follow_ups: false,
    is_administrator: false,
};

function renderErp(props = {}, page = {}) {
    installDom();
    setPage({ url: '/erp/crm/contacts', props: { auth: LIMITED_AUTH }, ...page });
    return mount(h(ErpLayout, { title: 'Contatos', firmName: 'Souza Advogados', ...props }, h('p', null, 'Corpo')));
}

const sidebarHrefs = (container) =>
    [...container.querySelectorAll('[data-shell="sidebar"] nav a')].map((link) => link.getAttribute('href'));

async function openCommandMenu() {
    await act(() => document.querySelector('[data-shell="search-button"]').click());
    return [...document.querySelectorAll('[role="option"]')].map((option) => option.textContent);
}

await test('ErpLayout: sidebar shows only links the user may open', async () => {
    const view = await renderErp();
    const hrefs = sidebarHrefs(view.container);
    assert.ok(hrefs.includes('/erp/crm/contacts'), 'permitted link');
    assert.ok(hrefs.includes('/erp/crm/agenda'), 'links without a permission stay visible');
    assert.ok(!hrefs.includes('/erp/financeiro'), 'finance.view missing');
    assert.ok(!hrefs.includes('/erp/crm/follow-ups'), 'not eligible for follow-ups');
    assert.ok(!hrefs.includes('/adm/seguranca'), 'administrator only');
    assert.ok(!hrefs.includes('/adm/site-identity'), 'no checklist shared');
    const current = view.container.querySelector('[data-shell="sidebar"] a[aria-current="page"]');
    assert.equal(current.getAttribute('href'), '/erp/crm/contacts');
});

await test('ErpLayout: module rail selects the panel; other modules stay in the DOM', async () => {
    const auth = { ...LIMITED_AUTH, permissions: ['law.cases.view'], is_administrator: true };
    const view = await renderErp({}, { url: '/erp/juridico/peticionamento', props: { auth } });
    const sidebar = view.container.querySelector('[data-shell="sidebar"]');
    const tab = (label) => sidebar.querySelector(`[role="tab"][aria-label="${label}"]`);
    const panel = (button) => document.getElementById(button.getAttribute('aria-controls'));
    const law = tab('Jurídico');
    assert.equal(law.getAttribute('aria-selected'), 'true', 'the module holding the current page is selected');
    assert.equal(panel(law).hidden, false);
    assert.ok(panel(law).querySelector('a[aria-current="page"][href="/erp/juridico/peticionamento"]'));
    const admin = tab('Administração');
    assert.equal(admin.getAttribute('aria-selected'), 'false');
    assert.equal(panel(admin).hidden, true);
    assert.ok(panel(admin).querySelector('a[href="/adm/seguranca"]'), 'hidden modules keep their links in the DOM');
    await act(() => admin.click());
    assert.equal(admin.getAttribute('aria-selected'), 'true');
    assert.equal(panel(admin).hidden, false);
    assert.equal(panel(law).hidden, true);
    assert.equal(sidebar.querySelector('h2').textContent, 'Administração');
    assert.equal(sidebarHrefs(view.container).includes('/seguranca/2fa'), false, 'personal 2FA is not a nav link');
});

await test('ErpLayout: command menu offers the same filtered links plus quick actions', async () => {
    await renderErp();
    const options = await openCommandMenu();
    assert.ok(options.some((text) => text.startsWith('Ir para o painel')));
    assert.ok(options.some((text) => text.startsWith('Alternar tema')));
    assert.ok(options.some((text) => text.startsWith('Clientes e leads')));
    for (const forbidden of ['Exportação contábil', 'Política de segurança', 'Valores de terceiros', 'Triagem']) {
        assert.ok(!options.some((text) => text.includes(forbidden)), `${forbidden} must not be offered`);
    }
    const contacts = [...document.querySelectorAll('[role="option"]')].find((o) =>
        o.textContent.startsWith('Clientes e leads'),
    );
    await act(() => contacts.click());
    assert.deepEqual(globalThis.__INERTIA_CALLS__, [['visit', '/erp/crm/contacts']]);
});

await test('ErpLayout: administrators and the site-identity checklist widen the menus', async () => {
    const auth = { ...LIMITED_AUTH, permissions: ['finance.view'], is_administrator: true };
    const view = await renderErp({}, { props: { auth, siteIdentity: { missing: [] } } });
    const hrefs = sidebarHrefs(view.container);
    for (const href of ['/erp/financeiro', '/erp/financeiro/exportacao', '/adm/seguranca', '/adm/site-identity']) {
        assert.ok(hrefs.includes(href), href);
    }
    const options = await openCommandMenu();
    assert.ok(options.some((text) => text.includes('Exportação contábil')));
});

await test('ErpLayout: Menu button opens the drawer; Escape closes it and refocuses the button', async () => {
    const view = await renderErp();
    const button = view.container.querySelector('[data-shell="menu-button"]');
    const drawer = document.getElementById(button.getAttribute('aria-controls'));
    assert.equal(drawer.tagName, 'DIALOG');
    assert.equal(button.getAttribute('aria-expanded'), 'false');
    button.focus();
    await act(() => button.click());
    assert.equal(button.getAttribute('aria-expanded'), 'true');
    assert.equal(drawer.open, true);
    assert.ok(drawer.contains(document.activeElement), 'focus moves into the drawer');
    assert.ok(drawer.querySelector('nav[aria-label="Navegação principal"] a[href="/erp/crm/contacts"]'));
    await act(() => drawer.dispatchEvent(new window.Event('cancel', { cancelable: true })));
    assert.equal(drawer.open, false);
    assert.equal(button.getAttribute('aria-expanded'), 'false');
    assert.equal(document.activeElement, button, 'focus returns to the Menu button');
    await act(() => button.click());
    await act(() => drawer.dispatchEvent(new window.MouseEvent('click', { bubbles: true })));
    assert.equal(drawer.open, false, 'a backdrop click closes');
});

await test('ErpLayout: the drawer closes on route change', async () => {
    const view = await renderErp();
    const button = view.container.querySelector('[data-shell="menu-button"]');
    await act(() => button.click());
    assert.equal(button.getAttribute('aria-expanded'), 'true');
    setPage({ url: '/erp/crm/agenda', props: { auth: LIMITED_AUTH } });
    await view.rerender(h(ErpLayout, { title: 'Agenda' }, h('p', null, 'Outra')));
    assert.equal(button.getAttribute('aria-expanded'), 'false');
    assert.equal(document.getElementById(button.getAttribute('aria-controls')).open, false);
});

await test('ErpLayout: plain top bar, OS-aware search trigger, landmarks and skip link', async () => {
    const view = await renderErp({ compact: true });
    const root = view.container.querySelector('[data-ui-app]');
    assert.ok(root, 'shell is opted in to the design system');
    const main = root.querySelector('main');
    assert.equal(main.id, 'conteudo-principal');
    assert.equal(main.hasAttribute('data-glass'), false);
    assert.equal(main.querySelector('[data-glass]'), null, 'no glass inside the content');
    assert.equal(main.querySelector('h1').textContent, 'Contatos');
    const topbar = root.querySelector('header[data-shell="topbar"]');
    assert.equal(topbar.hasAttribute('data-glass'), false, 'the top bar is a plain header');
    assert.match(topbar.className, /\bh-16\b/);
    assert.match(topbar.className, /\bborder-b\b/);
    assert.equal(topbar.querySelector('.ax-glass'), null);
    assert.equal(
        root.querySelector('aside[data-shell="sidebar"]').hasAttribute('data-glass'),
        false,
        'sidebar is a plain panel',
    );
    assert.equal(document.querySelector('dialog[data-shell="drawer"]').dataset.glass, 'frosted');
    const skip = root.querySelector('a[href="#conteudo-principal"]');
    assert.equal(skip.textContent, 'Ir para o conteúdo principal');
    assert.equal(topbar.querySelector('[role="group"][aria-label="Tema"]'), null, 'the theme toggle left the top bar');
    const search = root.querySelector('[data-shell="search-button"]');
    assert.match(search.textContent, /Buscar ou executar um comando…/);
    assert.equal(search.getAttribute('aria-haspopup'), 'dialog');
    assert.equal(search.getAttribute('aria-keyshortcuts'), 'Control+K', 'jsdom is not an Apple platform');
    assert.deepEqual(
        [...search.querySelectorAll('kbd')].map((kbd) => kbd.textContent),
        ['Ctrl', 'K'],
    );
    assert.ok(root.querySelector('[data-shell="sidebar"] nav[aria-label="Navegação principal"]'));
});

await test('ErpLayout: site-identity alert, supervision notice and logout', async () => {
    const props = { auth: LIMITED_AUTH, siteIdentity: { missing: ['phone'] }, supervisor_name: 'Carlos Lima' };
    const view = await renderErp({}, { props });
    const alert = view.container.querySelector('section[aria-labelledby="site-intake-status"]');
    assert.ok(alert, 'checklist alert rendered');
    assert.equal(alert.querySelectorAll('li').length, 1);
    assert.ok(alert.querySelector('a[href="/adm/site-identity"]'));
    assert.match(view.container.querySelector('[data-shell="supervision"]').textContent, /Carlos Lima/);
    const trigger = view.container.querySelector('[data-shell="sidebar"] button[aria-label^="Menu da conta"]');
    assert.equal(trigger.getAttribute('aria-expanded'), 'false');
    await act(() => trigger.click());
    const menu = document.getElementById(trigger.getAttribute('aria-controls'));
    assert.ok(menu.querySelector('a[href="/seguranca/2fa"]'), 'account and 2FA live in the account menu');
    assert.ok(menu.querySelector('[role="group"][aria-label="Tema"]'), 'theme control in the account menu');
    const logout = [...menu.querySelectorAll('button')].find((button) => button.textContent === 'Sair');
    await act(() => logout.click());
    assert.deepEqual(globalThis.__INERTIA_CALLS__, [['post', '/logout']]);
});

function renderPortal(props, flash) {
    installDom();
    setPage({ url: '/portal', props: { flash } });
    return mount(h(PortalLayout, { title: 'Meus processos', firmName: 'Souza Advogados', ...props }, 'Conteúdo'));
}

/* Some pages record who saw a sealed case when they are requested, so one loaded early is a false record (#402). */
await test('ErpLayout: a page is requested when someone opens it, never when they point at its link', () => {
    const root = new URL('../resources/js/', import.meta.url);
    const loadsEarly = readdirSync(root, { recursive: true }).filter(
        (path) =>
            /\.tsx?$/.test(path) &&
            /\sprefetch[=\s/>]|\.prefetch\(|usePrefetch/.test(readFileSync(new URL(path, root), 'utf8')),
    );
    assert.deepEqual(loadsEarly, []);
});

await test('PortalLayout: flash banner, links, logout forms, glass header and solid main', async () => {
    const view = await renderPortal({ authenticated: true, contactName: 'Maria Cliente' }, { status: 'Dados salvos.' });
    const root = view.container.querySelector('[data-ui-app]');
    assert.equal(root.querySelector('[role="status"]:not([aria-live])')?.textContent, 'Dados salvos.');
    const hrefs = [...root.querySelectorAll('nav a')].map((link) => link.getAttribute('href'));
    assert.deepEqual(hrefs, ['/portal', '/portal/faturas', '/portal/meus-dados', '/portal/privacidade']);
    const actions = [...root.querySelectorAll('nav form')].map((form) => [form.getAttribute('action'), form.method]);
    assert.deepEqual(actions, [
        ['/portal/sair', 'post'],
        ['/portal/sair-de-todos', 'post'],
    ]);
    assert.match(root.querySelector('nav').textContent, /Maria Cliente/);
    assert.equal(root.querySelector('header').dataset.glass, 'frosted');
    const main = root.querySelector('main#conteudo-principal');
    assert.equal(main.querySelector('[data-glass]'), null);
    assert.ok(root.querySelector('a[href="#conteudo-principal"]'));
    assert.ok(root.querySelector('[role="group"][aria-label="Tema"]'));
});

await test('PortalLayout: Menu disclosure toggles, Escape closes and refocuses; guests see privacy only', async () => {
    const view = await renderPortal({ authenticated: false }, undefined);
    const root = view.container.querySelector('[data-ui-app]');
    const hrefs = [...root.querySelectorAll('nav a')].map((link) => link.getAttribute('href'));
    assert.deepEqual(hrefs, ['/portal/privacidade']);
    assert.equal(root.querySelector('nav form'), null);
    const button = root.querySelector('[data-shell="menu-button"]');
    const nav = document.getElementById(button.getAttribute('aria-controls'));
    assert.equal(button.getAttribute('aria-expanded'), 'false');
    await act(() => button.click());
    assert.equal(button.getAttribute('aria-expanded'), 'true');
    assert.match(nav.className, /(^|\s)block/);
    nav.querySelector('a').focus();
    await act(() => key(document.activeElement, 'Escape'));
    assert.equal(button.getAttribute('aria-expanded'), 'false');
    assert.equal(document.activeElement, button);
});

await test('ErpLayout: a page change keeps data-theme on <html> (no light flash between shells)', async () => {
    const window = installDom();
    window.localStorage.setItem('actaz:theme', 'dark');
    setPage({ url: '/erp/crm/contacts', props: { auth: LIMITED_AUTH } });
    const view = await mount(h(ErpLayout, { key: 'a', title: 'Contatos' }, 'A'));
    const root = window.document.documentElement;
    assert.equal(root.getAttribute('data-theme'), 'dark');
    const records = [];
    const observer = new window.MutationObserver((list) => records.push(...list));
    observer.observe(root, { attributes: true, attributeFilter: ['data-theme'], attributeOldValue: true });
    await view.rerender(h(ErpLayout, { key: 'b', title: 'Agenda' }, 'B'));
    await new Promise((resolve) => setTimeout(resolve, 0));
    observer.disconnect();
    assert.equal(records.filter((record) => record.oldValue === null).length, 0, 'never removed and re-added');
    assert.equal(root.getAttribute('data-theme'), 'dark');
    await view.unmount();
    assert.equal(root.hasAttribute('data-theme'), false, 'leaving the app shell clears the theme');
});

await test('ErpLayout: the drawer never stays open at desktop width', async () => {
    installDom({ media: { '(min-width: 64rem)': true } });
    setPage({ url: '/erp', props: { auth: LIMITED_AUTH } });
    const view = await mount(h(ErpLayout, { title: 'Painel' }, 'A'));
    const button = view.container.querySelector('[data-shell="menu-button"]');
    await act(() => button.click());
    assert.equal(button.getAttribute('aria-expanded'), 'false');
});

await test('ErpShell: shows firm_name from page props when firm object is absent (#418)', async () => {
    installDom({ media: { '(min-width: 64rem)': true } });
    setPage({ url: '/erp/juridico/agentes', props: { auth: LIMITED_AUTH, firm_name: 'Escritório Silva' } });
    const view = await mount(h(ErpLayout, { title: 'Assistente' }, 'A'));
    const sidebar = view.container.querySelector('[data-shell="sidebar"]');
    assert.match(sidebar.textContent, /Escritório Silva/);
    assert.equal(sidebar.textContent.includes('ActaZ'), false);
    await view.unmount();
});
