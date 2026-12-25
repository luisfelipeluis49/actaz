// The client's own uploads on a requested document (#519): date, status and a download for each.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { installDom, mount } from './support/dom.mjs';
import { setPage } from './support/inertia-stub.mjs';

installDom();
const React = await import('react');
const alias = { '@inertiajs/react': 'tests/support/inertia-stub.mjs' };
const { DocumentRequestCard } = await bundle(
    'resources/js/components/portal/DocumentRequestCard.tsx',
    'ui-portal-own-files',
    alias,
);

const REQUEST = {
    id: 5,
    label: 'Comprovante de residência',
    expected_kind_label: 'Comprovante de residência',
    instruction: null,
    due_on: null,
    status_label: 'Em análise',
    client_message: null,
    can_upload: false,
    own_files: [],
};

async function renderCard(extra = {}) {
    installDom();
    setPage({ url: '/portal/processos/1', props: {} });
    await mount(React.createElement(DocumentRequestCard, { req: { ...REQUEST, ...extra } }));
}

await test('nothing sent yet: no empty list', async () => {
    await renderCard();
    assert.doesNotMatch(document.body.textContent, /Arquivos que você enviou/);
});

await test('each file has its date, format, status and a download link with its own name', async () => {
    const own_files = [
        { id: 9, sent_at: '2027-03-03T15:00:00Z', format: 'PDF', status_label: 'Em análise' },
        { id: 8, sent_at: '2027-03-02T15:00:00Z', format: 'JPG', status_label: 'Substituído' },
    ];
    await renderCard({ own_files });
    const rows = [...document.querySelectorAll('li li')];
    assert.equal(rows.length, 2);
    assert.match(rows[0].textContent, /Enviado em 03\/03\/2027.*\(PDF\).*Em análise/);
    assert.match(rows[1].textContent, /Substituído/);
    const links = [...document.querySelectorAll('a')];
    assert.deepEqual(
        links.map((link) => link.getAttribute('href')),
        ['/portal/documentos/9/download', '/portal/documentos/8/download'],
    );
    const names = links.map((link) => link.getAttribute('aria-label'));
    assert.match(names[0], /Baixar Comprovante de residência, enviado em 03\/03\/2027/);
    assert.notEqual(names[0], names[1]);
});
