// Federal legislation UI (#216): Assistente citation provenance for `federal_norm` /
// `federal_norm_article`, the corpus list with filters and the norm detail page with structured
// articles, provenance and the amendment history.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { act, installDom, mount } from './support/dom.mjs';
import { setPage } from './support/inertia-stub.mjs';

installDom();
const React = await import('react');
const alias = { '@inertiajs/react': 'tests/support/inertia-stub.mjs' };
const { CitationList } = await bundle('resources/js/components/assistente/CitationList.tsx', 'ui-fl-citations', alias);
const { default: IndexPage } = await bundle('resources/js/pages/Erp/Law/Legislation/Index.tsx', 'ui-fl-index', alias);
const { default: ShowPage } = await bundle('resources/js/pages/Erp/Law/Legislation/Show.tsx', 'ui-fl-show', alias);
const validity = await bundle('resources/js/components/law/authorities/validity.ts', 'ui-fl-validity');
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
const PLANALTO = 'https://www.planalto.gov.br/ccivil_03/_ato2015-2018/2015/lei/l13105.htm';

function normCitation(extra = {}) {
    return {
        ref_key: 'norma:3',
        kind: 'federal_norm',
        id: 3,
        label: 'Lei nº 13.105/2015 (CPC)',
        href: '/erp/juridico/legislacao/3',
        source_url: PLANALTO,
        retrieved_at: '2026-12-20T02:30:00Z',
        validity_status: 'vigente',
        validity_checked_at: '2026-12-19T15:00:00Z',
        ...extra,
    };
}

function articleCitation(extra = {}) {
    return normCitation({
        ref_key: 'artigo:41',
        kind: 'federal_norm_article',
        id: 41,
        label: 'CPC, Art. 219',
        href: '/erp/juridico/legislacao/3#art-219',
        source_url: `${PLANALTO}#art219`,
        ...extra,
    });
}

async function renderCitations(citations) {
    installDom();
    setPage({ url: '/erp/juridico/agentes/1', props: { auth: AUTH } });
    return mount(h(CitationList, { citations, title: 'Fontes citadas' }));
}

function norm(extra = {}) {
    return {
        id: 3,
        urn: 'urn:lex:br:federal:lei:2015-03-16;13105',
        norm_type: 'lei',
        norm_type_label: 'Lei',
        code: 'CPC',
        number: '13.105',
        year: 2015,
        title: 'Lei nº 13.105, de 16 de março de 2015',
        ementa: 'Código de Processo Civil.',
        source_url: PLANALTO,
        content_sha256: 'c'.repeat(64),
        validity_status: 'vigente',
        validity_status_label: 'Vigente',
        validity_checked_at: '2026-12-19T15:00:00Z',
        fetched_at: '2026-12-20T02:30:00Z',
        fetched_on_br: '19/12/2026',
        validity_warning: null,
        href: '/erp/juridico/legislacao/3',
        ...extra,
    };
}

async function renderIndex(extra = {}) {
    const window = installDom();
    globalThis.FormData = window.FormData;
    const props = {
        firm_name: 'Gammaro Gonçalves',
        filters: { q: '', norm_type: null, validity_status: null },
        norm_types: [
            { value: 'lei', label: 'Lei' },
            { value: 'decreto', label: 'Decreto' },
        ],
        validity_statuses: [
            { value: 'vigente', label: 'Vigente' },
            { value: 'revogada', label: 'Revogada' },
        ],
        norms: [norm()],
        total: 1,
        sync_enabled: true,
        ...extra,
    };
    setPage({ url: '/erp/juridico/legislacao', props: { auth: AUTH, ...props } });
    return mount(h(IndexPage, props));
}

const ARTICLE = {
    id: 41,
    anchor_id: 'art-219',
    article_key: '219',
    article_label: 'Art. 219',
    caput: 'Na contagem de prazo em dias, estabelecido por lei ou pelo juiz, computar-se-ão somente os dias úteis.',
    paragraphs_json: [
        {
            number: 'único',
            text: 'O disposto neste artigo aplica-se somente aos prazos processuais.',
        },
    ],
    incisos_json: [],
    full_text: '',
    revoked: false,
    revoked_by: null,
    redacao_dada_por: null,
    source_url: `${PLANALTO}#art219`,
    content_sha256: 'd'.repeat(64),
    fetched_at: '2026-12-20T02:30:00Z',
    fetched_on_br: '19/12/2026',
};

const STRUCTURED = {
    ...ARTICLE,
    id: 42,
    anchor_id: 'art-18',
    article_key: '18',
    article_label: 'Art. 18',
    caput: 'O titular dos dados pessoais tem direito a obter do controlador:',
    redacao_dada_por: 'Lei nº 14.365/2022',
    incisos_json: [
        { number: 'I', text: 'confirmação da existência de tratamento;' },
        {
            number: 'II',
            text: 'acesso aos dados;',
            alineas: [
                { letter: 'a', text: 'em formato simplificado;' },
                { letter: 'b', text: 'por declaração completa;', revoked: true },
            ],
        },
    ],
    paragraphs_json: [
        {
            number: '2',
            text: 'O titular pode opor-se a tratamento.',
            redacao_dada_por: 'Lei nº 13.853/2019',
            incisos: [{ number: 'I', text: 'nos casos de dispensa;', revoked: true }],
        },
    ],
};

const REVOKED = {
    ...ARTICLE,
    id: 43,
    anchor_id: 'art-1179',
    article_key: '1179',
    article_label: 'Art. 1.179',
    revoked: true,
    revoked_by: 'Lei nº 14.195/2021',
};

const REVISION = {
    id: 77,
    article_key: '18',
    change_kind: 'article_amended',
    change_kind_label: 'Redação alterada',
    previous_sha256: 'e'.repeat(64),
    new_sha256: 'f'.repeat(64),
    redacao_dada_por: 'Lei nº 14.365/2022',
    revoked_by: null,
    source_url: PLANALTO,
    detected_at: '2026-12-18T12:00:00Z',
};

async function renderShow(detail = {}, articles = [ARTICLE], revisions = []) {
    installDom();
    const { href: _href, ...base } = norm();
    const props = {
        firm_name: 'Gammaro Gonçalves',
        norm: {
            ...base,
            created_at: '2026-12-01T10:00:00Z',
            updated_at: '2026-12-20T02:30:00Z',
            ...detail,
        },
        articles,
        revisions,
    };
    setPage({
        url: '/erp/juridico/legislacao/3',
        props: { auth: AUTH, ...props },
    });
    return mount(h(ShowPage, props));
}

// --- validity helpers ------------------------------------------------------------------------

await test('validity: revogada / parcialmente_revogada badges; "Vigente" needs a check date', () => {
    assert.deepEqual(validity.validityBadgeFor('revogada', null), {
        key: 'revogada',
        label: 'Revogada',
        tone: 'danger',
    });
    assert.equal(validity.validityBadgeFor('parcialmente_revogada', null).label, 'Parcialmente revogada');
    assert.equal(validity.validityBadgeFor('parcialmente_revogada', null).tone, 'warning');
    assert.equal(validity.validityBadgeFor('vigente', null).label, 'Não verificado');
    assert.equal(validity.validityBadgeFor('vigente', '2026-12-19T15:00:00Z').label, 'Vigente');
    assert.equal(validity.validityBadgeFor('toString', null).key, 'unverified');
    assert.equal(validity.statusTone('revogada'), 'danger');
});

await test('validity: safeHttpsUrl stays strict (no trimming, no control chars, no userinfo)', () => {
    assert.equal(validity.safeHttpsUrl(PLANALTO), PLANALTO);
    for (const url of [` ${PLANALTO}`, `${PLANALTO}\n`, 'https://www.planalto.gov.br@evil.test/', 'http://x.test']) {
        assert.equal(validity.safeHttpsUrl(url), null, url);
    }
});

// --- CitationList ------------------------------------------------------------------------------

await test('citations: federal norm and article show provenance and the Planalto OAB reminder', async () => {
    await renderCitations([normCitation(), articleCitation()]);
    const item = $('[data-citation="artigo:41"]');
    assert.ok(Boolean(item?.hasAttribute('data-legislation-citation')));
    assert.equal($('a', item)?.getAttribute('href') ?? null, '/erp/juridico/legislacao/3#art-219');
    assert.equal($('[data-validity]', item)?.getAttribute('data-validity') ?? null, 'vigente');
    assert.equal(text('[data-retrieved-at]', item), 'Consultado em 19/12/2026');
    const source = $('[data-official-source]', item);
    assert.equal(source?.getAttribute('href') ?? null, `${PLANALTO}#art219`);
    assert.equal(source?.getAttribute('rel') ?? null, 'noopener noreferrer');
    assert.match(source?.textContent ?? '', /Fonte oficial/);
    assert.equal($('ul[aria-label="Legislação citada"]')?.children.length ?? 0, 2);
    assert.match(text('[data-oab-reminder]') ?? '', /portal oficial do Planalto/);
});

await test('citations: revogada, parcialmente_revogada and unchecked vigente badges', async () => {
    await renderCitations([
        normCitation({
            validity_status: 'revogada',
            validity_warning: 'Atenção: norma revogada.',
        }),
        articleCitation({
            validity_status: 'parcialmente_revogada',
            validity_checked_at: null,
        }),
        normCitation({ ref_key: 'norma:4', id: 4, validity_checked_at: undefined }),
    ]);
    const badges = $$('[data-legislation-citation] [data-validity]');
    assert.deepEqual(
        badges.map((b) => [b.getAttribute('data-tone'), b.textContent.replace('Vigência: ', '')]),
        [
            ['danger', 'Revogada'],
            ['warning', 'Parcialmente revogada'],
            ['warning', 'Não verificado'],
        ],
    );
    const unchecked = $('[data-citation="norma:4"]');
    assert.doesNotMatch(unchecked?.textContent ?? '', /Vigente/);
    assert.match(text('[data-validity-warning]', unchecked) ?? '', /portal oficial do Planalto/);
});

await test('citations: "redação dada por" warning is an alert; unsafe sources are not linked', async () => {
    const warning = 'Redação dada por Lei nº 14.365/2022.';
    await renderCitations([
        articleCitation({
            validity_warning: warning,
            source_url: ' javascript:alert(1)',
        }),
    ]);
    const item = $('[data-citation="artigo:41"]');
    assert.equal(text('[data-validity-warning]', item), warning);
    assert.equal($('[data-validity-warning]', item)?.getAttribute('role') ?? null, 'alert');
    assert.equal(Boolean($('[data-official-source]', item)), false);
});

await test('citations: legal authorities keep their own group next to legislation', async () => {
    const authority = {
        ...normCitation(),
        ref_key: 'autoridade:1',
        kind: 'legal_authority',
        id: 1,
    };
    await renderCitations([authority, articleCitation()]);
    assert.ok(Boolean($('ul[aria-label="Jurisprudência citada"] [data-citation="autoridade:1"]')));
    assert.ok(Boolean($('ul[aria-label="Legislação citada"] [data-citation="artigo:41"]')));
    assert.equal($$('[data-oab-reminder]').length, 2);
});

// --- Index -------------------------------------------------------------------------------------

await test('index: header, subtitle, search filters and a norm card', async () => {
    await renderIndex();
    assert.equal(text('h1'), 'Legislação Federal (Planalto / LexML)');
    assert.match(text('[data-legislation-subtitle]') ?? '', /responsabilidade do advogado/);
    assert.ok(Boolean($('form[role="search"] input[name="q"]')));
    assert.deepEqual(
        $$('select[name="norm_type"] option').map((o) => o.textContent),
        ['Todas', 'Lei', 'Decreto'],
    );
    assert.ok(Boolean($('select[name="validity_status"] option[value="revogada"]')));
    const card = $('[data-norm="3"]');
    assert.equal($('h3 a', card)?.getAttribute('href') ?? null, '/erp/juridico/legislacao/3');
    assert.match(card?.textContent ?? '', /Lei.*CPC/);
    assert.equal($('[data-validity]', card)?.getAttribute('data-validity') ?? null, 'vigente');
    assert.equal(text('[data-ementa-preview]', card), 'Código de Processo Civil.');
    assert.match(text('[data-norm-urn]', card) ?? '', /urn:lex:br:federal:lei:2015-03-16;13105/);
    assert.equal(text('[data-retrieved-at]', card), 'Consultado em 19/12/2026');
    assert.equal($('[data-official-source]', card)?.getAttribute('href') ?? null, PLANALTO);
    assert.equal(text('[data-norms-total]'), '1 norma encontrada');
    assert.equal(Boolean($('[data-sync-disabled]')), false);
});

await test('index: warnings inside cards are notes, and unchecked vigente never reads "Vigente"', async () => {
    const warning = 'Atenção: norma revogada. Não utilize como legislação vigente.';
    await renderIndex({
        norms: [
            norm({ validity_status: 'revogada', validity_warning: warning }),
            norm({
                id: 4,
                validity_checked_at: null,
                href: '/erp/juridico/legislacao/4',
            }),
        ],
        total: 2,
    });
    const revoked = $('[data-norm="3"]');
    assert.match(text('[data-validity]', revoked) ?? '', /Revogada/);
    assert.equal(text('[data-validity-warning]', revoked), warning);
    assert.equal($('[data-validity-warning]', revoked)?.getAttribute('role') ?? null, 'note');
    const unchecked = $('[data-norm="4"]');
    assert.match(text('[data-validity]', unchecked) ?? '', /Não verificado/);
    assert.equal($('[data-validity-warning]', unchecked)?.getAttribute('role') ?? null, 'note');
    assert.equal($$('[data-norm] [role="alert"]').length, 0);
});

await test('index: filter submits a GET with non-empty values; clear resets', async () => {
    await renderIndex({
        filters: { q: 'CPC', norm_type: 'lei', validity_status: null },
    });
    assert.equal($('input[name="q"]')?.value ?? null, 'CPC');
    await act(() => $('form[role="search"]').requestSubmit());
    assert.deepEqual(calls(), [['get', '/erp/juridico/legislacao', { q: 'CPC', norm_type: 'lei' }]]);
    const clear = $$('button').find((b) => b.textContent.trim() === 'Limpar');
    await act(() => clear.click());
    assert.deepEqual(calls()[1], ['get', '/erp/juridico/legislacao', undefined]);
});

await test('index: empty state and sync-disabled notice', async () => {
    await renderIndex({ norms: [], total: 0, sync_enabled: false });
    assert.equal(text('[data-norms-empty]'), 'Nenhuma norma encontrada');
    assert.equal(Boolean($('[data-norm]')), false);
    assert.equal($('[data-sync-disabled]')?.getAttribute('role') ?? null, 'note');
    assert.match(text('[data-sync-disabled]') ?? '', /desativada/);
});

await test('index: the Jurídico nav links to the federal corpus', async () => {
    const { NAV_SECTIONS, flattenNavItems } = await bundle('resources/js/layouts/erp/nav.ts', 'ui-fl-nav');
    const item = NAV_SECTIONS.flatMap((s) => flattenNavItems(s.items)).find(
        (i) => i.href === '/erp/juridico/legislacao',
    );
    assert.equal(item?.label ?? null, 'Legislação');
    assert.equal(item?.permission ?? null, 'law.cases.view');
});

// --- Show --------------------------------------------------------------------------------------

await test('show: header, provenance and article anchors', async () => {
    await renderShow();
    assert.equal(text('h1'), 'Lei nº 13.105, de 16 de março de 2015');
    assert.ok($$('a[href="/erp/juridico/legislacao"]').some((a) => a.textContent === '← Voltar à legislação'));
    assert.match(text('[data-ementa]') ?? '', /Código de Processo Civil/);
    assert.equal(Boolean($('[data-validity-warning]')), false);
    const provenance = $('[data-provenance]');
    for (const dt of $$('[data-provenance] dt')) {
        assert.equal(dt.parentElement?.parentElement?.tagName ?? null, 'DL');
    }
    assert.equal(text('[data-urn]', provenance), 'urn:lex:br:federal:lei:2015-03-16;13105');
    const link = $('[data-official-source]', provenance);
    assert.equal(link?.getAttribute('href') ?? null, PLANALTO);
    assert.match(link?.textContent ?? '', new RegExp(PLANALTO.replace(/[.?]/g, '\\$&')));
    assert.equal(text('[data-retrieved-at]', provenance), '19/12/2026');
    assert.equal(text('[data-checked-at]', provenance), '19/12/2026');
    assert.equal(text('[data-sha256]', provenance), 'c'.repeat(64));
    const article = $('article#art-219');
    assert.ok(Boolean(article));
    assert.match(article?.className ?? '', /scroll-mt-24/);
    assert.match(article?.className ?? '', /target:ring-2/);
    assert.equal(text('h3', article), 'Art. 219');
    assert.match(text('[data-caput]', article) ?? '', /somente os dias úteis/);
    assert.match(text('[data-paragraph]', article) ?? '', /^Parágrafo único\. O disposto/);
    assert.equal(text('[data-retrieved-at]', article), 'Consultado em 19/12/2026');
    assert.equal($('[data-official-source]', article)?.getAttribute('href') ?? null, `${PLANALTO}#art219`);
    assert.equal(text('[data-revisions-empty]'), 'Nenhuma alteração detectada desde a coleta inicial.');
});

await test('show: structured incisos, alíneas and paragraphs with redação and revoked flags', async () => {
    await renderShow({}, [STRUCTURED]);
    const article = $('article#art-18');
    assert.match(text('[data-article-redacao]', article) ?? '', /Redação dada por Lei nº 14\.365\/2022/);
    const incisos = $$(':scope > div > ol[aria-label="Incisos"] > li', article);
    assert.deepEqual(
        incisos.map((li) => li.getAttribute('data-inciso')),
        ['I', 'II'],
    );
    const alineas = $$('[data-alinea]', incisos[1]);
    assert.deepEqual(
        alineas.map((li) => li.getAttribute('data-alinea')),
        ['a', 'b'],
    );
    assert.equal(Boolean($('[data-provision-revoked]', alineas[0])), false);
    assert.equal(text('[data-provision-revoked]', alineas[1]), 'Revogado');
    const paragraph = $('[data-paragraph="2"]', article);
    assert.match(paragraph?.textContent ?? '', /^§ 2º\. O titular pode opor-se/);
    assert.match(text('[data-provision-redacao]', paragraph) ?? '', /Redação dada por Lei nº 13\.853\/2019/);
    assert.equal(text('[data-inciso="I"] [data-provision-revoked]', paragraph), 'Revogado');
});

await test('show: a revoked article shows the danger badge and who revoked it', async () => {
    await renderShow({}, [REVOKED]);
    const article = $('article#art-1179');
    assert.equal($('[data-article-revoked]', article)?.getAttribute('data-tone') ?? null, 'danger');
    assert.equal(text('[data-revoked-by]', article), 'Revogado por Lei nº 14.195/2021.');
    assert.match($('[data-caput]', article)?.className ?? '', /line-through/);
});

await test('show: revoked or unchecked norms get a prominent alert', async () => {
    const warning = 'Atenção: norma revogada. Não utilize como legislação vigente.';
    await renderShow({
        validity_status: 'revogada',
        validity_warning: warning,
        validity_checked_at: null,
    });
    assert.equal($('[data-validity-warning]')?.getAttribute('role') ?? null, 'alert');
    assert.equal(text('[data-validity-warning]'), warning);
    assert.equal($('[data-validity]')?.getAttribute('data-tone') ?? null, 'danger');
    assert.equal(text('[data-checked-at]'), 'Não verificada');
    await renderShow({ validity_checked_at: null });
    assert.match(text('[data-validity-warning]') ?? '', /portal oficial do Planalto/);
    assert.doesNotMatch(text('header') ?? '', /Vigente/);
});

await test('show: amendment history with article, redação and hash prefixes', async () => {
    await renderShow(
        {},
        [ARTICLE],
        [
            REVISION,
            {
                ...REVISION,
                id: 78,
                article_key: null,
                change_kind: 'norm_updated',
                change_kind_label: 'Norma atualizada',
                redacao_dada_por: null,
                previous_sha256: null,
            },
        ],
    );
    const entry = $('[data-revision="77"]');
    assert.match(entry?.textContent ?? '', /Redação alterada/);
    assert.equal(text('[data-revision-article]', entry), 'Art. 18');
    assert.match(entry?.textContent ?? '', /Detectada em 18\/12\/2026/);
    assert.equal(text('[data-revision-redacao]', entry), 'Redação dada por Lei nº 14.365/2022');
    const hashes = $$('code', entry);
    assert.equal(hashes[0]?.textContent ?? null, `${'e'.repeat(12)}…`);
    assert.equal(hashes[0]?.getAttribute('title') ?? null, 'e'.repeat(64));
    assert.equal(hashes[1]?.getAttribute('title') ?? null, 'f'.repeat(64));
    const normLevel = $('[data-revision="78"]');
    assert.equal(Boolean($('[data-revision-article]', normLevel)), false);
    assert.equal($$('code', normLevel)[0]?.textContent ?? null, '—');
    assert.equal(Boolean($('[data-revisions-empty]')), false);
});
