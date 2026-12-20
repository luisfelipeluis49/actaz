// Legal-authority corpus UI (#215): shared Assistente citation provenance, the STF/STJ corpus
// list with filters and the authority detail page with provenance and revision history.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { act, installDom, mount } from './support/dom.mjs';
import { setPage } from './support/inertia-stub.mjs';

installDom();
const React = await import('react');
const alias = { '@inertiajs/react': 'tests/support/inertia-stub.mjs' };
const { CitationList } = await bundle('resources/js/components/assistente/CitationList.tsx', 'ui-la-citations', alias);
const { AuditAnswer } = await bundle('resources/js/components/assistente/AuditSections.tsx', 'ui-la-audit', alias);
const { default: IndexPage } = await bundle(
    'resources/js/pages/Erp/Law/LegalAuthorities/Index.tsx',
    'ui-la-index',
    alias,
);
const { default: ShowPage } = await bundle('resources/js/pages/Erp/Law/LegalAuthorities/Show.tsx', 'ui-la-show', alias);
const h = React.createElement;

const AUTH = {
    user: { name: 'Ana' },
    permissions: ['law.cases.view'],
    is_administrator: false,
};
const $ = (selector, root = document) => root.querySelector(selector);
const $$ = (selector, root = document) => [...root.querySelectorAll(selector)];
const text = (selector, root = document) => $(selector, root)?.textContent ?? null;
const calls = () => globalThis.__INERTIA_CALLS__;

const INTERNAL = {
    ref_key: 'processo:7',
    kind: 'processo',
    id: 7,
    label: 'Processo 0001',
    href: '/erp/juridico/cases/7',
};

function authorityCitation(extra = {}) {
    return {
        ref_key: 'autoridade:1',
        kind: 'legal_authority',
        id: 1,
        label: 'STJ — Súmula 7 (Reexame de prova)',
        href: '/erp/juridico/autoridades/1',
        source_url: 'https://scon.stj.jus.br/SCON/sumstj/toc.jsp?livre=7',
        retrieved_at: '2026-12-20T02:30:00Z',
        validity_status: 'vigente',
        validity_checked_at: '2026-12-19T15:00:00Z',
        ...extra,
    };
}

function authority(extra = {}) {
    return {
        id: 1,
        court: 'STJ',
        kind: 'sumula',
        kind_label: 'Súmula',
        identifier: 'Súmula 7',
        title: 'Reexame de prova',
        enunciado: 'A pretensão de simples reexame de prova não enseja recurso especial.',
        source_url: 'https://scon.stj.jus.br/SCON/sumstj/toc.jsp?livre=7',
        edition: 'RSTJ 1990',
        published_on: '1990-07-03',
        validity_status: 'vigente',
        validity_status_label: 'Vigente',
        validity_checked_at: '2026-12-19T15:00:00Z',
        retrieved_at: '2026-12-20T02:30:00Z',
        text_sha256: 'a'.repeat(64),
        validity_warning: null,
        href: '/erp/juridico/autoridades/1',
        ...extra,
    };
}

async function renderCitations(citations) {
    installDom();
    setPage({ url: '/erp/juridico/agentes/1', props: { auth: AUTH } });
    return mount(h(CitationList, { citations, title: 'Fontes citadas' }));
}

function indexProps(extra = {}) {
    return {
        firm_name: 'Gammaro Gonçalves',
        filters: { q: '', court: null, kind: null, validity_status: null },
        courts: ['STF', 'STJ'],
        kinds: [
            { value: 'sumula', label: 'Súmula' },
            { value: 'tema_repetitivo', label: 'Tema Repetitivo' },
        ],
        validity_statuses: [
            { value: 'vigente', label: 'Vigente' },
            { value: 'nao_verificada', label: 'Não verificada' },
        ],
        authorities: [authority()],
        total: 1,
        sync_enabled: true,
        ...extra,
    };
}

async function renderIndex(extra = {}) {
    const window = installDom();
    // The filter form reads its fields with `new FormData(form)`: use the DOM's FormData, not Node's.
    globalThis.FormData = window.FormData;
    const props = indexProps(extra);
    setPage({
        url: '/erp/juridico/autoridades',
        props: { auth: AUTH, ...props },
    });
    return mount(h(IndexPage, props));
}

async function renderShow(detail = {}, revisions = []) {
    installDom();
    const { href: _href, ...base } = authority();
    const props = {
        firm_name: 'Gammaro Gonçalves',
        authority: {
            ...base,
            created_at: '2026-12-01T10:00:00Z',
            updated_at: '2026-12-20T02:30:00Z',
            ...detail,
        },
        revisions,
    };
    setPage({
        url: '/erp/juridico/autoridades/1',
        props: { auth: AUTH, ...props },
    });
    return mount(h(ShowPage, props));
}

// --- CitationList ---------------------------------------------------------------------------

await test('citations: internal ERP citations stay plain links without provenance', async () => {
    await renderCitations([INTERNAL]);
    const link = $('[data-citation="processo:7"] a');
    assert.equal(link?.getAttribute('href') ?? null, '/erp/juridico/cases/7');
    assert.equal(Boolean($('[data-authority-citation]')), false);
    assert.equal(Boolean($('[data-validity]')), false);
    assert.equal(Boolean($('[data-oab-reminder]')), false);
});

await test('citations: an authority shows validity, retrieval date, official source and OAB reminder', async () => {
    await renderCitations([INTERNAL, authorityCitation()]);
    const item = $('[data-citation="autoridade:1"]');
    assert.ok(Boolean(item));
    assert.equal($('a', item)?.getAttribute('href') ?? null, '/erp/juridico/autoridades/1');
    assert.equal($('[data-validity]', item)?.getAttribute('data-validity') ?? null, 'vigente');
    assert.match(text('[data-validity]', item) ?? '', /Vigente/);
    assert.equal(text('[data-retrieved-at]', item), 'Consultado em 19/12/2026');
    const source = $('[data-official-source]', item);
    assert.equal(source?.getAttribute('href') ?? null, 'https://scon.stj.jus.br/SCON/sumstj/toc.jsp?livre=7');
    assert.equal(source?.getAttribute('target') ?? null, '_blank');
    assert.equal(source?.getAttribute('rel') ?? null, 'noopener noreferrer');
    assert.match(source?.textContent ?? '', /Fonte oficial/);
    assert.equal(Boolean($('[data-validity-warning]', item)), false);
    assert.match(text('[data-oab-reminder]') ?? '', /confirme o enunciado e a vigência na fonte oficial/);
});

await test('citations: "Vigente" without validity_checked_at falls back to "Não verificado"', async () => {
    await renderCitations([authorityCitation({ validity_checked_at: undefined })]);
    const item = $('[data-citation="autoridade:1"]');
    assert.equal($('[data-validity]', item)?.getAttribute('data-validity') ?? null, 'unverified');
    assert.match(text('[data-validity]', item) ?? '', /Não verificado/);
    assert.doesNotMatch(item?.textContent ?? '', /Vigente/);
    assert.match(text('[data-validity-warning]', item) ?? '', /confirme no portal oficial/);
});

await test('citations: nao_verificada shows "Não verificado" and the server warning', async () => {
    const warning = 'Vigência não verificada automaticamente; confirme no portal oficial do tribunal antes de citar.';
    await renderCitations([
        authorityCitation({
            validity_status: 'nao_verificada',
            validity_checked_at: undefined,
            validity_warning: warning,
        }),
    ]);
    const item = $('[data-citation="autoridade:1"]');
    assert.match(text('[data-validity]', item) ?? '', /Não verificado/);
    assert.doesNotMatch(item?.textContent ?? '', /Vigente/);
    assert.equal(text('[data-validity-warning]', item), warning);
    assert.equal($('[data-validity-warning]', item)?.getAttribute('role') ?? null, 'alert');
});

await test('citations: cancelled and superseded authorities get a danger badge', async () => {
    await renderCitations([
        authorityCitation({
            validity_status: 'cancelada',
            validity_warning: 'Atenção: enunciado cancelado.',
        }),
        authorityCitation({
            ref_key: 'autoridade:2',
            id: 2,
            validity_status: 'superada',
        }),
    ]);
    const [cancelled, superseded] = $$('[data-authority-citation] [data-validity]');
    assert.equal(cancelled?.getAttribute('data-tone') ?? null, 'danger');
    assert.match(cancelled?.textContent ?? '', /Cancelada/);
    assert.equal(superseded?.getAttribute('data-tone') ?? null, 'danger');
    assert.match(superseded?.textContent ?? '', /Superada/);
});

await test('citations: non-https official sources are never linked', async () => {
    for (const url of [
        'javascript:alert(1)',
        'http://scon.stj.jus.br/x',
        '//evil.test/x',
        'data:text/html,hi',
        ' JAVASCRIPT:alert(1)',
    ]) {
        await renderCitations([authorityCitation({ source_url: url })]);
        assert.equal(Boolean($('[data-official-source]')), false, url);
        assert.equal(
            $$('a').some((a) => /^(javascript|http:|data:|\/\/)/i.test(a.getAttribute('href') ?? '')),
            false,
            url,
        );
    }
});

await test('safeHttpsUrl: rejects whitespace, control chars and userinfo; link text equals href', async () => {
    const { safeHttpsUrl } = await bundle('resources/js/components/law/authorities/validity.ts', 'ui-la-validity');
    for (const url of [
        'https://a\tb',
        'https://a\nb',
        ' https://ok',
        'https://u:p@host',
        'https://trusted@evil.test',
    ]) {
        assert.equal(safeHttpsUrl(url), null, JSON.stringify(url));
    }
    assert.equal(safeHttpsUrl('https://scon.stj.jus.br/x'), 'https://scon.stj.jus.br/x');
});

await test('audit view: AuditAnswer shows authority provenance through the shared list', async () => {
    installDom();
    setPage({ url: '/erp/juridico/agentes/1/auditoria', props: { auth: AUTH } });
    const run = {
        id: 9,
        answer: 'Incide a Súmula 7 [autoridade:1].',
        citations: [INTERNAL, authorityCitation({ validity_checked_at: null })],
        has_uncited_claims: false,
        fabricated_citations: [],
        citation_verification_unavailable: false,
    };
    await mount(h(AuditAnswer, { run }));
    assert.ok(Boolean($('[data-citation="processo:7"]')));
    const item = $('[data-citation="autoridade:1"]');
    assert.match(text('[data-validity]', item) ?? '', /Não verificado/);
    assert.equal(text('[data-retrieved-at]', item), 'Consultado em 19/12/2026');
    assert.ok(Boolean($('[data-official-source]', item)));
});

// --- Index ----------------------------------------------------------------------------------

await test('index: renders header, subtitle, filters and an authority card', async () => {
    await renderIndex();
    assert.equal(text('h1'), 'Jurisprudência e Súmulas (STF/STJ)');
    assert.match(text('[data-authorities-subtitle]') ?? '', /verificação de vigência na fonte oficial/);
    assert.ok(Boolean($('form[role="search"] input[name="q"]')));
    const courtOptions = $$('select[name="court"] option').map((o) => o.textContent);
    assert.deepEqual(courtOptions, ['Todos', 'STF', 'STJ']);
    assert.ok(Boolean($('select[name="kind"] option[value="tema_repetitivo"]')));
    assert.ok(Boolean($('select[name="validity_status"] option[value="nao_verificada"]')));
    const card = $('[data-authority="1"]');
    assert.equal($('h3 a', card)?.getAttribute('href') ?? null, '/erp/juridico/autoridades/1');
    assert.match(card?.textContent ?? '', /STJ.*Súmula.*Súmula 7/);
    assert.match(text('[data-enunciado-preview]', card) ?? '', /simples reexame de prova/);
    assert.equal($('[data-validity]', card)?.getAttribute('data-validity') ?? null, 'vigente');
    assert.match(card?.textContent ?? '', /Publicado em 03\/07\/1990/);
    assert.equal(text('[data-retrieved-at]', card), 'Consultado em 19/12/2026');
    assert.ok(Boolean($('[data-official-source]', card)));
    assert.equal(text('[data-authorities-total]'), '1 enunciado encontrado');
});

await test('index: a vigente row without validity_checked_at reads "Não verificado"', async () => {
    await renderIndex({
        authorities: [authority({ validity_checked_at: null })],
    });
    const card = $('[data-authority="1"]');
    assert.equal($('[data-validity]', card)?.getAttribute('data-validity') ?? null, 'unverified');
    assert.doesNotMatch(card?.textContent ?? '', /Vigente/);
    assert.ok(Boolean($('[data-validity-warning]', card)));
});

await test('index: cancelled row shows the warning and an unsafe source is not linked', async () => {
    const warning = 'Atenção: enunciado cancelado pelo tribunal. Não utilize como precedente ativo.';
    await renderIndex({
        authorities: [
            authority({
                validity_status: 'cancelada',
                validity_warning: warning,
                source_url: 'http://x.test',
            }),
        ],
    });
    const card = $('[data-authority="1"]');
    assert.match(text('[data-validity]', card) ?? '', /Cancelada/);
    assert.equal(text('[data-validity-warning]', card), warning);
    assert.equal($('[data-validity-warning]', card)?.getAttribute('role') ?? null, 'note');
    assert.equal(Boolean($('[data-official-source]', card)), false);
    assert.match(card?.textContent ?? '', /Link oficial indisponível/);
});

await test('index: filter submits a GET with only non-empty values; clear resets', async () => {
    await renderIndex({
        filters: { q: 'reexame', court: 'STJ', kind: null, validity_status: null },
    });
    assert.equal($('input[name="q"]')?.value ?? null, 'reexame');
    assert.equal($('select[name="court"]')?.value ?? null, 'STJ');
    await act(() => $('form[role="search"]').requestSubmit());
    assert.deepEqual(calls(), [['get', '/erp/juridico/autoridades', { q: 'reexame', court: 'STJ' }]]);
    const clear = $$('button').find((b) => b.textContent.trim() === 'Limpar');
    await act(() => clear.click());
    assert.deepEqual(calls()[1], ['get', '/erp/juridico/autoridades', undefined]);
});

await test('index: empty state when no authority matches', async () => {
    await renderIndex({ authorities: [], total: 0 });
    assert.equal(text('[data-authorities-empty]'), 'Nenhum enunciado encontrado');
    assert.equal(Boolean($('[data-authority]')), false);
});

await test('index: the Jurídico nav links to the corpus', async () => {
    const { NAV_SECTIONS, flattenNavItems } = await bundle('resources/js/layouts/erp/nav.ts', 'ui-la-nav');
    const item = NAV_SECTIONS.flatMap((s) => flattenNavItems(s.items)).find(
        (i) => i.href === '/erp/juridico/autoridades',
    );
    assert.equal(item?.label ?? null, 'Jurisprudência');
    assert.equal(item?.permission ?? null, 'law.cases.view');
});

// --- Show -----------------------------------------------------------------------------------

const REVISION = {
    id: 31,
    previous_enunciado: 'Texto antigo do enunciado.',
    new_enunciado: 'A pretensão de simples reexame de prova não enseja recurso especial.',
    previous_sha256: 'b'.repeat(64),
    new_sha256: 'a'.repeat(64),
    previous_status: 'vigente',
    previous_status_label: 'Vigente',
    new_status: 'cancelada',
    new_status_label: 'Cancelada',
    change_kind: 'both',
    change_kind_label: 'Alteração de enunciado e vigência',
    source_url: 'https://scon.stj.jus.br/x',
    detected_at: '2026-12-18T12:00:00Z',
};

await test('show: full enunciado, OAB notice and provenance metadata', async () => {
    await renderShow();
    assert.equal(text('h1'), 'STJ — Súmula 7');
    const backLinks = $$('a[href="/erp/juridico/autoridades"]').map((a) => a.textContent);
    assert.ok(backLinks.includes('← Voltar à jurisprudência'));
    assert.equal(text('[data-enunciado]'), 'A pretensão de simples reexame de prova não enseja recurso especial.');
    assert.match(text('[data-oab-reminder]') ?? '', /o advogado deve conferir a redação e a vigência/);
    const provenance = $('[data-provenance]');
    for (const dt of $$('[data-provenance] dt')) {
        assert.equal(dt.parentElement?.parentElement?.tagName ?? null, 'DL');
    }
    assert.equal($('[data-official-source]', provenance)?.getAttribute('href') ?? null, authority().source_url);
    assert.match(provenance?.textContent ?? '', /RSTJ 1990/);
    assert.equal(text('[data-published-on]'), '03/07/1990');
    assert.equal(text('[data-retrieved-at]'), '19/12/2026');
    assert.equal(text('[data-checked-at]'), '19/12/2026');
    assert.equal(text('[data-sha256]'), 'a'.repeat(64));
    assert.equal(Boolean($('[data-validity-warning]')), false);
    assert.equal($('[data-validity]')?.getAttribute('data-validity') ?? null, 'vigente');
    assert.equal(
        text('[data-revisions-empty]'),
        'Nenhuma alteração de texto ou status detectada desde a coleta inicial.',
    );
});

await test('show: cancelled authority gets a prominent alert banner', async () => {
    const warning = 'Atenção: enunciado cancelado pelo tribunal. Não utilize como precedente ativo.';
    await renderShow({
        validity_status: 'cancelada',
        validity_status_label: 'Cancelada',
        validity_warning: warning,
    });
    const banner = $('[data-validity-warning]');
    assert.equal(banner?.getAttribute('role') ?? null, 'alert');
    assert.equal(banner?.textContent ?? null, warning);
    assert.equal($('[data-validity]')?.getAttribute('data-tone') ?? null, 'danger');
});

await test('show: nao_verificada shows "Não verificado", a warning and "Não verificada" check date', async () => {
    await renderShow({
        validity_status: 'nao_verificada',
        validity_status_label: 'Não verificada',
        validity_checked_at: null,
        validity_warning:
            'Vigência não verificada automaticamente; confirme no portal oficial do tribunal antes de citar.',
    });
    assert.match(text('[data-validity]') ?? '', /Não verificado/);
    assert.equal($('[data-validity-warning]')?.getAttribute('role') ?? null, 'alert');
    assert.equal(text('[data-checked-at]'), 'Não verificada');
});

await test('show: vigente without a check date never reads "Vigente"', async () => {
    await renderShow({ validity_checked_at: null });
    assert.equal($('[data-validity]')?.getAttribute('data-validity') ?? null, 'unverified');
    assert.ok(Boolean($('[data-validity-warning]')));
    assert.doesNotMatch(text('header') ?? '', /Vigente/);
});

await test('show: revision history lists status and text changes with hash prefixes', async () => {
    await renderShow({}, [REVISION]);
    const entry = $('[data-revision="31"]');
    assert.ok(Boolean(entry));
    assert.match(entry?.textContent ?? '', /Alteração de enunciado e vigência/);
    assert.match(entry?.textContent ?? '', /Detectada em 18\/12\/2026/);
    assert.match(entry?.textContent ?? '', /Vigência anterior.*Vigente.*Nova vigência.*Cancelada/);
    assert.match(entry?.textContent ?? '', /Texto antigo do enunciado\./);
    assert.match(entry?.textContent ?? '', new RegExp(`${'b'.repeat(12)}…`));
    assert.match(entry?.textContent ?? '', new RegExp(`${'a'.repeat(12)}…`));
    assert.equal(Boolean($('[data-revisions-empty]')), false);
});

await test('show: a status-only revision hides the text comparison', async () => {
    await renderShow({}, [
        {
            ...REVISION,
            change_kind: 'status_changed',
            change_kind_label: 'Alteração de vigência',
        },
    ]);
    const entry = $('[data-revision="31"]');
    assert.doesNotMatch(entry?.textContent ?? '', /Enunciado anterior/);
    assert.match(entry?.textContent ?? '', /Nova vigência/);
});
