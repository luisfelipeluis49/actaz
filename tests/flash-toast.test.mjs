// The answer to a save is a toast, and it is given once: a partial reload keeps the props of the page.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { installDom, mount } from './support/dom.mjs';
import { setPage } from './support/inertia-stub.mjs';

installDom();
const React = await import('react');
const h = React.createElement;
const alias = { '@inertiajs/react': 'tests/support/inertia-stub.mjs' };
const Page = (await bundle('resources/js/pages/Erp/Notifications/Index.tsx', 'flash-toast', alias)).default;

const props = {
    notifications: { items: [], page: 1, per_page: 25, total: 0, has_more: false },
    unread_count: 0,
    filter: 'all',
    preferences: { email_notifications: false, items: [] },
    outbox_recent_failures: [],
};
const said = () => [...document.querySelectorAll('[role="status"]')].filter((e) => /Tudo lido/.test(e.textContent));

await test('the answer is given once, also when the page is read again in part', async () => {
    setPage({ url: '/erp/notificacoes', props: { auth: { user: null, permissions: [] }, status: 'Tudo lido.' } });
    const view = await mount(h(Page, props));
    assert.equal(said().length, 1);
    assert.equal(globalThis.__INERTIA_PAGE__.props.status, null);

    // As Inertia does for a partial reload: a new page object with the props that were there.
    const page = globalThis.__INERTIA_PAGE__;
    globalThis.__INERTIA_PAGE__ = { ...page, props: { ...page.props } };
    await view.rerender(h(Page, { ...props, unread_count: 1 }));
    assert.equal(said().length, 1);
});
