// DJEN monitoring by party name and custom terms (#217): watchlist setup, homonym-gated review, read-only view.
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { test } from 'node:test';

import { bundle, readRepoFile } from './support/bundle.mjs';
import { act, installDom, mount } from './support/dom.mjs';
import { setPage } from './support/inertia-stub.mjs';

installDom();
const React = await import('react');
const alias = { '@inertiajs/react': 'tests/support/inertia-stub.mjs' };
const { default: Watchlist } = await bundle(
    'resources/js/pages/Erp/Law/Publications/Watchlist.tsx',
    'ui-publication-watchlists',
    alias,
);
const h = React.createElement;
const BASE = '/erp/juridico/publicacoes/monitoramento-nomes';

const WATCHLISTS = [
    {
        id: 11,
        kind: 'contact',
        contact_id: 3,
        contact_name: 'Maria Aparecida Lima',
        term: 'Maria Aparecida Lima',
        purpose_note: null,
        active: true,
        pending_hits_count: 1,
        created_at: '2026-12-01T12:00:00Z',
    },
    {
        id: 12,
        kind: 'custom_term',
        contact_id: null,
        contact_name: null,
        term: 'Construtora Horizonte',
        purpose_note: 'Parte contrária em ação revisional do cliente',
        active: false,
        pending_hits_count: 0,
        created_at: '2026-12-02T12:00:00Z',
    },
];

function hit(extra = {}) {
    return {
        id: 41,
        watchlist_id: 11,
        watchlist_kind: 'contact',
        contact_id: 3,
        contact_name: 'Maria Aparecida Lima',
        legal_case_id: null,
        case_title: null,
        source: 'djen',
        source_id: 'abc',
        tribunal: 'TJSP',
        case_number: '1000123-45.2026.8.26.0100',
        availability_date: '2026-12-15',
        matched_term: 'Maria Aparecida Lima',
        excerpt: 'Intimação de <b>Maria Aparecida Lima</b> para manifestação.',
        source_url: 'https://comunica.pje.jus.br/consulta?id=1',
        status: 'pending_review',
        homonym_warning: true,
        homonym_confirmed: false,
        reviewed_by_name: null,
        reviewed_at: null,
        expires_at: '2027-01-14T12:00:00Z',
        revision: 3,
        ...extra,
    };
}

const COUNTS = [
    { key: 'pending_review', count: 1 },
    { key: 'linked', count: 0 },
    { key: 'dismissed', count: 0 },
    { key: 'all', count: 1 },
];

function props(overrides = {}) {
    return {
        firm: { id: 1, name: 'Souza Advogados' },
        watchlists: WATCHLISTS,
        contacts: [
            { id: 3, name: 'Maria Aparecida Lima', contact_type: 'client' },
            { id: 4, name: 'João Pedro Souza', contact_type: 'lead' },
        ],
        hits: [hit()],
        cases: [
            {
                id: 9,
                title: 'Lima x Banco',
                case_number: '1000123-45.2026.8.26.0100',
            },
        ],
        filters: { status: 'pending_review' },
        counts: COUNTS,
        watchlist_enabled: true,
        can_manage: true,
        ...overrides,
    };
}

function render(overrides = {}) {
    installDom();
    setPage({
        url: BASE,
        props: { auth: { user: { name: 'Ana' }, permissions: [] } },
    });
    globalThis.__INERTIA_ERRORS__ = undefined;
    globalThis.__INERTIA_FORM_ERRORS__ = undefined;
    const element = (extra) => h(Watchlist, props({ ...overrides, ...extra }));
    return mount(element()).then((view) => ({
        ...view,
        update: (extra) => view.rerender(element(extra)),
    }));
}

async function change(element, value) {
    const proto = Object.getPrototypeOf(element);
    const checkable = element.type === 'checkbox' || element.type === 'radio';
    await act(() => {
        if (checkable) {
            element.click();
            return;
        }
        Reflect.set(proto, 'value', value, element);
        element.dispatchEvent(new window.Event('input', { bubbles: true }));
        if (element.tagName === 'SELECT') element.dispatchEvent(new window.Event('change', { bubbles: true }));
    });
}

const submit = (form) => act(() => form.dispatchEvent(new window.Event('submit', { bubbles: true, cancelable: true })));
const calls = () => globalThis.__INERTIA_CALLS__;
const has = (selector, root = document) => Boolean(root.querySelector(selector));

async function openAddDialog(view) {
    await act(() => view.container.querySelector('[data-watchlist-add]').click());
    return document.querySelector('form#publication-watchlist-add');
}

await test('disabled feature flag shows the paused-sync banner while setup still works', async () => {
    let view = await render({ watchlist_enabled: false });
    const banner = view.container.querySelector('[data-watchlist-disabled]');
    assert.match(banner?.textContent ?? '', /pausada até a confirmação dos termos de uso do DJEN \(#81\)/);
    assert.ok(has('[data-watchlist-add]', view.container), 'setup stays available');
    assert.ok(has('[data-hit-link]', view.container), 'review stays available');

    view = await render();
    assert.equal(has('[data-watchlist-disabled]', view.container), false);
    assert.match(view.container.querySelector('[data-watchlist-retention]')?.textContent ?? '', /30 dias/);
});

await test('contact watchlist posts only the contact id (term derived server-side)', async () => {
    const view = await render();
    const form = await openAddDialog(view);
    assert.match(form.textContent, /LGPD/);
    await submit(form);
    assert.match(form.textContent, /Selecione um contato do escritório/);
    assert.equal(calls().length, 0);

    await change(form.querySelector('select'), '4');
    await submit(form);
    assert.deepEqual(calls(), [['post', BASE, { kind: 'contact', contact_id: 4, term: null, purpose_note: null }]]);
});

await test('custom term requires term and purpose (≥5 chars) before posting', async () => {
    const view = await render();
    const form = await openAddDialog(view);
    await change(form.querySelectorAll('input[type="radio"]')[1], true);
    await change(form.querySelector('input[type="text"]'), 'Abc');
    await submit(form);
    assert.match(form.textContent, /pelo menos 5 caracteres/);
    assert.match(form.textContent, /Informe a finalidade jurídica/);
    assert.equal(calls().length, 0);

    await change(form.querySelector('input[type="text"]'), '  Construtora Alfa  ');
    await change(form.querySelector('textarea'), 'Parte contrária no processo do cliente');
    await submit(form);
    assert.deepEqual(calls(), [
        [
            'post',
            BASE,
            {
                kind: 'custom_term',
                contact_id: null,
                term: 'Construtora Alfa',
                purpose_note: 'Parte contrária no processo do cliente',
            },
        ],
    ]);
});

await test('watchlist table: toggle and delete with a surfaced server error', async () => {
    const view = await render();
    const rows = view.container.querySelectorAll('[data-watchlist-row]');
    assert.equal(rows.length, 2);
    assert.match(rows[0].textContent, /Pausar/);
    assert.match(rows[1].textContent, /Retomar/);
    assert.equal(rows[1].querySelector('[data-watchlist-status]')?.textContent, 'Pausado');

    await act(() => view.container.querySelector('[data-watchlist-toggle="11"]').click());
    assert.deepEqual(calls(), [['post', `${BASE}/11/alternar`]]);

    globalThis.__INERTIA_ERRORS__ = {
        message: 'Este monitoramento possui resultados vinculados. Pause o monitoramento em vez de excluí-lo.',
    };
    await act(() => view.container.querySelector('[data-watchlist-delete="11"]').click());
    await act(() => document.querySelector('[data-watchlist-delete-confirm]').click());
    assert.deepEqual(calls()[1], ['delete', `${BASE}/11`, {}]);
    assert.match(document.querySelector('[data-watchlist-delete-error]')?.textContent ?? '', /resultados vinculados/);
});

await test('pending hit: homonym warning, safe excerpt and source link, expiry note', async () => {
    const view = await render();
    const card = view.container.querySelector('[data-hit="41"]');
    assert.match(
        card.querySelector('[data-homonym-warning]')?.textContent ?? '',
        /Possível homônimo — confirme antes de vincular; nenhum processo ou prazo é criado automaticamente/,
    );
    assert.equal(has('b', card.querySelector('[data-hit-excerpt]')), false, 'excerpt is plain text');
    const source = card.querySelector('[data-hit-source]');
    assert.equal(source?.getAttribute('target'), '_blank');
    assert.equal(source?.getAttribute('rel'), 'noopener noreferrer');
    assert.match(card.textContent, /15\/12\/2026/);
    assert.match(card.querySelector('[data-hit-expires]')?.textContent ?? '', /14\/01\/2027/);

    const unsafe = await render({
        hits: [hit({ source_url: 'javascript:alert(1)' })],
    });
    assert.equal(has('[data-hit-source]', unsafe.container), false);
});

await test('linking requires homonym confirmation and posts the live revision', async () => {
    const view = await render();
    await act(() => view.container.querySelector('[data-hit-link="41"]').click());
    const form = () => document.querySelector('form#watchlist-link-41');
    assert.equal(form().querySelector('[data-link-contact]')?.value, '3', 'contact prefilled from the hit');
    await submit(form());
    assert.match(form().textContent, /Confirme a verificação de homônimos/);
    assert.equal(calls().length, 0);

    await change(form().querySelector('[data-homonym-confirm]'), true);
    await change(form().querySelector('[data-link-contact]'), '');
    await submit(form());
    assert.match(form().textContent, /Selecione um contato ou um processo/);
    assert.equal(calls().length, 0);

    await change(form().querySelector('[data-link-case]'), '9');
    await view.update({ hits: [hit({ revision: 5 })] });
    await submit(form());
    assert.deepEqual(calls(), [
        [
            'post',
            `${BASE}/resultados/41/vincular`,
            {
                homonym_confirmed: true,
                contact_id: null,
                legal_case_id: 9,
                revision: 5,
            },
        ],
    ]);
});

await test('dismissing posts only the revision', async () => {
    const view = await render();
    await act(() => view.container.querySelector('[data-hit-dismiss="41"]').click());
    assert.deepEqual(calls(), [['post', `${BASE}/resultados/41/descartar`, { revision: 3 }]]);
});

await test('read-only viewer sees watchlists and hits without management controls', async () => {
    const view = await render({ can_manage: false, contacts: [], cases: [] });
    assert.equal(view.container.querySelectorAll('[data-watchlist-row]').length, 2);
    assert.ok(has('[data-hit="41"]', view.container));
    assert.ok(has('[data-homonym-warning]', view.container));
    for (const selector of [
        '[data-watchlist-add]',
        '[data-watchlist-toggle]',
        '[data-watchlist-delete]',
        '[data-hit-link]',
        '[data-hit-dismiss]',
    ]) {
        assert.equal(has(selector, view.container), false, selector);
    }
    assert.match(view.container.textContent, /Somente usuários com permissão de gestão/);
});

await test('linked hits show the review trail and no expiry', async () => {
    const linked = hit({
        status: 'linked',
        legal_case_id: 9,
        case_title: 'Lima x Banco',
        reviewed_by_name: 'Ana',
        reviewed_at: '2026-12-16T15:00:00Z',
    });
    const view = await render({ hits: [linked], filters: { status: 'linked' } });
    const card = view.container.querySelector('[data-hit="41"]');
    assert.match(card.textContent, /Analisado por Ana em 16\/12\/2026/);
    assert.equal(card.querySelector('a[href="/erp/juridico/cases/9"]')?.textContent ?? null, 'Lima x Banco');
    assert.equal(has('[data-hit-expires]', card), false);
    assert.equal(has('[data-hit-link]', card), false);
    assert.equal(
        view.container.querySelector('[data-hit-filter="linked"]')?.getAttribute('aria-current') ?? null,
        'page',
    );
});

await test('watchlist sources use semantic tokens only and no raw HTML', async () => {
    const files = [
        'resources/js/pages/Erp/Law/Publications/Watchlist.tsx',
        'resources/js/components/publications/watchlist/AddWatchlistDialog.tsx',
        'resources/js/components/publications/watchlist/WatchlistTable.tsx',
        'resources/js/components/publications/watchlist/HitsInbox.tsx',
        'resources/js/components/publications/watchlist/HitCard.tsx',
        'resources/js/components/publications/watchlist/LinkHitDialog.tsx',
        'resources/js/components/publications/watchlist/types.ts',
    ];
    for (const file of files) {
        const source = await readFile(readRepoFile(file), 'utf8');
        assert.doesNotMatch(source, /\bslate-\d/, file);
        assert.doesNotMatch(source, /\bbg-white\b|\btext-white\b/, file);
        assert.doesNotMatch(source, /dangerouslySetInnerHTML/, file);
    }
    const view = await render();
    // The page's own markup; the shell chrome hosts vendored Liquid Glass controls (#379).
    assert.doesNotMatch(view.container.querySelector('main').innerHTML, /\bslate-|\bbg-white\b|\btext-white\b/);
});
