// The client reads the interim answer to a deletion request in the portal (#519).
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { installDom, mount } from './support/dom.mjs';
import { setPage } from './support/inertia-stub.mjs';

installDom();
const React = await import('react');
const alias = { '@inertiajs/react': 'tests/support/inertia-stub.mjs' };
const { default: Page } = await bundle('resources/js/pages/Portal/MyData.tsx', 'ui-portal-my-data', alias);

const REQUEST = {
    id: 5,
    request_type: 'eliminacao',
    received_on: '2026-12-01',
    due_on: '2026-12-16',
    status: 'recebida',
    response_text: null,
    response_sent_at: null,
    interim_text: null,
    export_status: null,
    export_expires_at: null,
    can_download_export: false,
};

async function text(changes) {
    installDom();
    setPage({ url: '/portal/meus-dados', props: {} });
    const requests = [{ ...REQUEST, ...changes }];
    const view = await mount(React.createElement(Page, { firm: { id: 1, name: 'Souza' }, contact: {}, requests }));
    return view.container.textContent;
}

await test('an interim answer is shown, and the page says that the request is still in analysis', async () => {
    const shown = await text({ interim_text: 'Recebemos o seu pedido.' });
    assert.match(shown, /o pedido ainda está em análise/);
    assert.match(shown, /Recebemos o seu pedido\./);
});

await test('without one there is no such line', async () => {
    assert.doesNotMatch(await text({}), /Resposta provisória/);
});
