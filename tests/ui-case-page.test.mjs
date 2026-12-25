// The case page (#395): its parts and their names, what comes next, and the forms built from their buttons.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { act, installDom, mount } from './support/dom.mjs';
import { setPage } from './support/inertia-stub.mjs';

installDom();
const React = await import('react');
const alias = { '@inertiajs/react': 'tests/support/inertia-stub.mjs' };
const { default: CaseShow } = await bundle('resources/js/pages/Erp/Law/Cases/Show.tsx', 'ui-case-page', alias);
const h = React.createElement;

const DAY_MS = 86_400_000;
/** The civil day in São Paulo, `n` days from now. */
const day = (n) =>
    new Date(Date.now() + n * DAY_MS).toLocaleDateString('sv-SE', { timeZone: 'America/Sao_Paulo' }).slice(0, 10);

const legalCase = {
    id: 5,
    case_type: 'judicial',
    title: 'Ação de cobrança',
    status: 'active',
    case_number: '0000005-00.2026.8.26.0100',
    court: 'TJSP',
    court_unit: null,
    district: null,
    state: null,
    instance: null,
    phase: null,
    practice_area: 'civil',
    client_polo: 'ativo',
    subject: null,
    opposing_party: 'Construtora Sul Ltda.',
    cause_value_cents: 1_000_000,
    opened_on: '2026-01-10',
    closed_on: null,
    description: null,
    outcome: null,
    outcome_at: null,
    outcome_amount: null,
    revision: 3,
};

const confidentiality = {
    is_sealed: false,
    strict_seal: false,
    can_manage_strict: false,
    strict_needs_membership: false,
    views: [],
    can_manage_members: false,
    members: [],
    candidates: [],
    can_view_credentials: false,
    can_manage_credentials: false,
    credentials: [],
    secrecy_lifted_on: null,
    can_lift_secrecy: false,
    can_handle_erasure: true,
    retention_until: null,
};

const deadline = (id, fatal, extra = {}) => ({
    id,
    title: `Prazo ${id}`,
    kind: 'procedural',
    soft_deadline: fatal,
    fatal_deadline: fatal,
    completed_at: null,
    cancelled_at: null,
    publication_review_id: null,
    portal_visible: false,
    ...extra,
});

const requirement = (id, extra = {}) => ({
    id,
    label: `Documento ${id}`,
    expected_kind: 'rg_cnh',
    expected_kind_label: 'RG / CNH',
    max_age_days: null,
    status: 'pendente',
    manual_validation: false,
    contact_id: 9,
    contact_name: 'Marina Costa',
    vault_document_id: null,
    vault_document_title: null,
    reviewed_by_name: null,
    reviewed_at: null,
    review_notes: null,
    latest_result: null,
    history: [],
    ...extra,
});

const pageProps = (extra = {}) => ({
    firm: { id: 1, name: 'Escritório Teste' },
    can_manage: true,
    can_log_expenses: true,
    can_view_fees: true,
    can_validate_documents: true,
    ai_validation_enabled: true,
    document_expected_kinds: [{ value: 'rg_cnh', label: 'RG / CNH' }],
    document_requirements: [],
    case_contacts: [
        { id: 4, name: 'Aldo Reis' },
        { id: 9, name: 'Marina Costa' },
    ],
    case_vault_documents: [],
    practice_areas: [{ value: 'civil', label: 'Direito Civil' }],
    legal_case: legalCase,
    client: { id: 9, name: 'Marina Costa', email: null, phone: null },
    responsible: { id: 7, name: 'Ana Souza' },
    deadlines: [],
    tasks: [],
    activity: [],
    confidentiality,
    can_manage_portal: true,
    portal_enabled: false,
    portal_status_summary: null,
    portal_summary_unreadable: false,
    portal_publications: [],
    ...extra,
});

const courtEvents = (hearings = []) => ({
    hearings,
    examinations: [],
    members: [],
    hearing_rules: [],
    derived_rules: [],
    can_manage: true,
    can_create_deadlines: true,
});

async function open(extra = {}, shared = {}) {
    installDom();
    const user = { id: 7, name: 'Ana Souza', email: 'ana@escritorio.test' };
    const props = pageProps(extra);
    setPage({
        url: '/erp/juridico/cases/5',
        props: { auth: { user, permissions: [] }, errors: {}, court_events: courtEvents(), ...shared, ...props },
    });
    globalThis.__INERTIA_ERRORS__ = undefined;
    globalThis.__INERTIA_FORM_ERRORS__ = undefined;
    return mount(h(CaseShow, props));
}

const calls = () => globalThis.__INERTIA_CALLS__;
const $ = (selector, root = document) => root.querySelector(selector);
const $$ = (selector, root = document) => [...root.querySelectorAll(selector)];
const textOf = (element) => element?.textContent.trim() ?? null;
const button = (label, root = document) => $$('button', root).find((item) => textOf(item) === label);
const press = (label, root) => act(() => button(label, root).click());
/** Answers the question of the shell's own dialog. */
const answer = (label) => press(label, $('dialog[open]'));
const section = (headingId) => $(`#${headingId}`)?.closest('section') ?? null;

function setValue(element, value) {
    const protos = { SELECT: window.HTMLSelectElement, TEXTAREA: window.HTMLTextAreaElement };
    const proto = protos[element.tagName] ?? window.HTMLInputElement;
    Object.getOwnPropertyDescriptor(proto.prototype, 'value').set.call(element, value);
    element.dispatchEvent(new window.Event(element.tagName === 'SELECT' ? 'change' : 'input', { bubbles: true }));
}

const nav = () => $('nav[aria-label="Partes do processo"]');

await test('parts: every name in the row leads to a part of the page, in the same order', async () => {
    await open();
    const links = $$('a', nav());
    assert.deepEqual(links.map(textOf), [
        'Resumo',
        'Andamentos',
        'Prazos e tarefas',
        'Audiências',
        'Documentos',
        'Partes',
        'Portal e sigilo',
    ]);
    const parts = links.map((link) => $(link.getAttribute('href')));
    assert.equal(parts.every(Boolean), true);
    assert.equal(
        parts.every((part, index) => index === 0 || parts[index - 1].nextElementSibling === part),
        true,
    );
    assert.equal(textOf($('[aria-current="location"]', nav())), 'Resumo');
});

await test('parts: choosing one marks it and moves the focus to its first title', async () => {
    await open();
    await act(() => $('a[href="#documentos"]', nav()).click());
    assert.equal(textOf($('[aria-current="location"]', nav())), 'Documentos');
    assert.equal(document.activeElement.id, 'case-document-requirements');
});

await test('what comes next: late deadlines, the nearest of each kind, in the order of the days', async () => {
    const hearing = {
        id: 1,
        date: day(5),
        start_time: '14:00',
        status: 'scheduled',
        hearing_type: 'conciliation',
        mode: 'remote',
        location: null,
    };
    const task = { id: 1, title: 'Reunir provas', status: 'todo', area: 'legal', due_on: day(1), assignee_name: null };
    await open(
        {
            deadlines: [
                deadline(1, day(-3)),
                deadline(2, day(-9), { completed_at: '2026-12-01T10:00:00Z' }),
                deadline(3, day(12)),
                deadline(4, day(30)),
            ],
            tasks: [task],
        },
        { court_events: courtEvents([{ ...hearing, id: 2, date: day(-1) }, hearing]) },
    );
    const rows = $$('li', section('case-next'));
    assert.deepEqual(
        rows.map((row) => textOf($('a, p', row))),
        ['Prazo 1', 'Reunir provas', 'Audiência: Conciliação/mediação', 'Prazo 3'],
    );
    assert.deepEqual(
        rows.map((row) => textOf($('[data-tone]', row))),
        ['Venceu há 3 dias', 'Vence amanhã', 'Em 5 dias', 'Fatal em 12 dias'],
    );
    assert.equal(textOf($('a[href="#prazos"]', nav())), 'Prazos e tarefas4');
});

await test('a form is built from its button, takes the focus and becomes the button again', async () => {
    await open();
    const box = section('case-outcome');
    assert.equal($$('form', box).length, 0);
    await press('Registrar desfecho', box);
    assert.equal(Boolean(button('Registrar desfecho', box)), false);
    assert.equal(document.activeElement.id, 'outcome');
    await press('Cancelar', box);
    assert.equal($$('form', box).length, 0);
    assert.equal(textOf(document.activeElement), 'Registrar desfecho');
});

await test('a form that the server refuses stays open with the reason; one it takes goes away', async () => {
    await open();
    const box = section('case-outcome');
    await press('Registrar desfecho', box);
    globalThis.__INERTIA_ERRORS__ = { outcome_at: 'Informe a data do desfecho.' };
    await act(() => setValue($('#outcome', box), $('#outcome option:nth-child(2)', box).value));
    await press('Salvar desfecho', box);
    assert.equal(textOf($('[role="alert"]', box)), 'Informe a data do desfecho.');
    globalThis.__INERTIA_ERRORS__ = undefined;
    await press('Salvar desfecho', box);
    assert.equal($$('form', box).length, 0);
    const [method, url, data] = calls().at(-1);
    assert.deepEqual([method, url, data.revision], ['put', '/erp/juridico/cases/5/desfecho', 3]);
});

await test('required documents: the client is the holder at first, and removing one asks before', async () => {
    await open({ document_requirements: [requirement(1)] });
    const box = section('case-document-requirements');
    await press('Adicionar documento exigido', box);
    assert.equal($('#doc-req-contact', box).value, '9');
    assert.equal(Boolean(button('Enviar arquivo', box)), true);

    const remove = async () => {
        await act(() => $('button[aria-label="Ações de Documento 1"]').click());
        await act(() =>
            $$('[role="menuitem"]')
                .find((item) => textOf(item) === 'Remover')
                .click(),
        );
    };
    await remove();
    await answer('Cancelar');
    assert.deepEqual(calls(), []);
    await remove();
    await answer('Remover');
    assert.deepEqual(calls(), [['delete', '/erp/juridico/processos/5/documentos-exigidos/1']]);
});

await test('sealed case: the log names each screen and keeps the older views behind a button', async () => {
    const view = (index, surface) => ({
        user_name: 'Ana Souza',
        surface,
        viewed_at: `2026-12-${String(20 - index).padStart(2, '0')}T12:00:00Z`,
    });
    const views = ['dossier', 'timesheet', 'uma_tela_nova', 'deadline', 'publication', 'case_edit', 'filing_proof'];
    await open({
        confidentiality: { ...confidentiality, is_sealed: true, views: views.map((name, index) => view(index, name)) },
    });
    const log = section('case-access-log');
    assert.equal($$('li', log).length, 5);
    assert.deepEqual($$('li p', log).slice(0, 3).map(textOf), [
        'Ana Souza · Página do processo',
        'Ana Souza · Horas',
        'Ana Souza · Outra tela',
    ]);
    await press('Mostrar mais 2', log);
    assert.equal($$('li', log).length, 7);
});

await test('strict secrecy and removing a member ask first', async () => {
    const member = (id, name) => ({ user_id: id, name, added_at: '2026-12-01T12:00:00Z' });
    await open({
        confidentiality: {
            ...confidentiality,
            is_sealed: true,
            can_manage_strict: true,
            can_manage_members: true,
            members: [member(7, 'Ana Souza'), member(8, 'Bruno Lima')],
        },
    });
    const box = section('case-confidentiality');
    const askBoth = async (strict, member) => {
        await press('Ativar sigilo estrito', box);
        await answer(strict);
        await act(() => $('button[aria-label="Remover acesso de Bruno Lima"]', box).click());
        await answer(member);
    };
    await askBoth('Cancelar', 'Cancelar');
    assert.deepEqual(calls(), []);
    await askBoth('Ativar sigilo estrito', 'Remover acesso');
    assert.deepEqual(calls(), [
        ['put', '/erp/juridico/cases/5/sigilo-estrito', { strict: true }],
        ['delete', '/erp/juridico/cases/5/membros/8'],
    ]);
});

await test('portal off: what the client would see waits behind a button; its forms show the refusals', async () => {
    const publication = {
        id: 3,
        availability_date: '2026-12-10',
        document_type: 'Despacho',
        portal_visible: false,
        portal_summary: null,
        portal_summary_approved_at: null,
    };
    await open({ portal_publications: [publication] });
    const box = section('case-portal-heading');
    assert.match(box.textContent, /O cliente não vê este processo/);
    assert.equal(Boolean(button('Escrever resumo', box)), false);
    await press('Preparar o que o cliente verá', box);
    await press('Escrever resumo', box);
    globalThis.__INERTIA_ERRORS__ = { portal_summary: 'Informe um resumo em linguagem clara.' };
    await press('Salvar andamento', box);
    assert.equal(textOf($('[role="alert"]', box)), 'Informe um resumo em linguagem clara.');
    assert.deepEqual(calls(), [
        ['put', '/erp/juridico/cases/5/publicacoes/3/portal', { portal_visible: false, portal_summary: '' }],
    ]);
});

await test('LGPD erasure is a rare action: it opens from "Mais", with its rule', async () => {
    await open();
    assert.equal(Boolean($('#case-erasure-received_on')), false);
    await press('Mais');
    await act(() => $('[role="menuitem"]').click());
    const dialog = $('#case-erasure-received_on').closest('dialog');
    assert.match(dialog.textContent, /LGPD, art\. 7º, VI/);
    assert.equal($('form', dialog).getAttribute('action'), '/erp/juridico/cases/5/pedidos-eliminacao');
});

const PLACE = {
    code: '8.26',
    name: null,
    answered: false,
    asks_place: true,
    in_comarca: true,
    can_change: true,
    court: '8.26',
    units: [{ court_id: 1, court_unit_id: 12, code: '8.26/12', label: 'TJSP — Comarca de Santos — 8.26/12' }],
    counted_elsewhere: [],
};
const IN_SANTOS = { ...PLACE, code: '8.26/12', name: 'Comarca de Santos', answered: true, asks_place: false };
const calendar = () => section('case-calendar');

await test('the calendar of the deadlines: which comarca counts, who said it, and the way to change it', async () => {
    await open();
    assert.equal(calendar(), null, 'a court without places of its own has nothing to choose');
    await open({ calendar_place: { ...PLACE, can_change: false } });
    assert.match(textOf(calendar()), /Comarca não definida.*não entram no cálculo/);
    assert.equal($$('button', calendar()).length, 0);

    await open({ calendar_place: PLACE });
    await press('Informar comarca', calendar());
    await act(() => setValue($('#case_place'), '8.26/12'));
    await act(() => $('#case_place').form.requestSubmit());
    const [method, url, sent] = calls().at(-1);
    assert.deepEqual([method, url], ['put', '/erp/juridico/cases/5/calendario']);
    assert.equal(sent.case_place, '8.26/12');
});

await test('deadlines counted with another comarca are listed with both dates', async () => {
    const row = {
        id: 3,
        title: 'Apelação',
        fatal_deadline: '2027-01-26',
        counted_with: null,
        fatal_date: '2027-01-27',
        act_place: 'case',
    };
    const place = IN_SANTOS;
    const listed = (can_correct) => ({ calendar_place: { ...place, counted_elsewhere: [{ ...row, can_correct }] } });
    await open(listed(true));
    assert.match(
        document.body.textContent,
        /sem comarca, prazo fatal 26\/01\/2027; com Comarca de Santos, 27\/01\/2027/,
    );
    assert.equal($$('a[href="/erp/juridico/prazos/3/correcao?calendario=processo"]').length, 1);
    await open(listed(false));
    assert.equal($$('a[href*="correcao"]').length, 0);
    assert.equal($$('a[href="/erp/juridico/prazos/3"]').length, 1);
});

await test('the later date of the comarca is never on offer for an act that may come from elsewhere', async () => {
    const row = {
        id: 3,
        title: 'Apelação',
        fatal_deadline: '2027-01-26',
        counted_with: null,
        fatal_date: null,
        act_place: 'unknown',
        can_correct: true,
    };
    const text = () => document.body.textContent;
    const list = (...rows) => open({ calendar_place: { ...IN_SANTOS, counted_elsewhere: rows } });
    await list(row);
    assert.match(text(), /sem comarca, prazo fatal 26\/01\/2027; confira o órgão/);
    assert.doesNotMatch(text(), /27\/01\/2027/);
    assert.equal($$('a[href="/erp/juridico/prazos/3/correcao"]').length, 1);

    const santos = { counted_with: 'Comarca de Santos', fatal_deadline: '2027-01-27', fatal_date: '2027-01-26' };
    await list({ ...row, ...santos, act_place: 'tribunal' });
    assert.match(
        text(),
        /com Comarca de Santos, prazo fatal 27\/01\/2027; pelo órgão do ato, sem comarca, 26\/01\/2027/,
    );
    assert.equal($$('a[href="/erp/juridico/prazos/3/correcao?calendario=tribunal"]').length, 1);
});

await test('a case on appeal is not asked for its comarca, and the page says why', async () => {
    await open({ calendar_place: { ...PLACE, asks_place: false, in_comarca: false } });
    assert.match(textOf(calendar()), /não está na primeira instância.*não entram no cálculo/);
    assert.equal($$('button', calendar()).length, 0);
});

await test('a criminal case sends people to the form that asks for the kind of count', async () => {
    const hearing = {
        id: 1,
        date: day(5),
        start_time: '14:00',
        starts_at: `${day(5)}T14:00`,
        hearing_type: 'instruction',
        hearing_type_label: 'Audiência de instrução',
        mode: 'virtual',
        status: 'scheduled',
    };
    await open({}, { court_events: { ...courtEvents([hearing]), criminal: true } });
    assert.equal($$('a[href="/erp/juridico/prazos/novo?processo=5"]').length >= 1, true);
    assert.match(document.body.textContent, /processo penal|área penal/);
});

const hit = (extra) => ({
    kind: 'exact_name',
    side: 'opposing_party',
    source: 'client',
    name: 'Construtora Sul Ltda.',
    group: 0,
    case_id: null,
    title: null,
    number: null,
    contact_id: null,
    contact_name: null,
    record_id: null,
    cleared: false,
    ...extra,
});
const report = (hits, extra = {}) => ({
    hits,
    snapshot: 'lido',
    unresolved: hits.some(({ cleared }) => !cleared),
    similar_names_available: true,
    can_clear: true,
    message: null,
    ...extra,
});
const CHECK = '/erp/juridico/cases/5/verificacoes-de-conflito';
const CLEAR = '/erp/juridico/cases/5/liberacoes-de-conflito';
/** The warning above the parts of the case. */
const warning = () => {
    const link = $$('a[href="#partes"]').find((item) => textOf(item) === 'Ver detalhes');
    return link ? link.parentElement.parentElement.textContent : null;
};

await test('conflicts: the warning stands above the case, and a case that nobody checked says so', async () => {
    await open({ conflict_status: 'possible' });
    assert.match(warning(), /Possível conflito de interesses/);
    await open({ conflict_status: 'incomplete' });
    assert.match(warning(), /Verificação de conflitos não concluída/);
    assert.match(textOf(section('case-conflicts')), /Verificação de conflitos não concluída/);
    await open({ conflict_status: null });
    assert.equal(warning(), null);
    assert.match(textOf(section('case-conflicts')), /Conflitos ainda não verificados/);
    assert.doesNotMatch(document.body.textContent, /Nenhum possível conflito/);
    await open({ conflict_status: 'possible', can_manage: false });
    assert.match(warning(), /Possível conflito/);
    assert.equal(Boolean(button('Verificar conflitos')), false, 'only who may edit the case checks it');
});

await test('conflicts: the saved result of a case names its frequent parties', async () => {
    await open({ conflict_status: 'clear', conflict_frequent_parties: ['Banco Aurora'] });
    const shown = textOf(section('case-conflicts'));
    assert.match(shown, /Nenhum possível conflito/);
    assert.match(shown, /Banco Aurora é parte contrária frequente: processos contra essa parte não geram aviso\./);
});

await test('conflicts: a merge of the client asks for a new check until somebody checks', async () => {
    await open({ conflict_status: null, conflict_client_merged: true });
    assert.match(warning(), /Verifique os conflitos novamente/);
    assert.match(textOf(section('case-conflicts')), /foi unido a outro contato/);
    globalThis.__HTTP__ = { [`post ${CHECK}`]: { status: 'clear', report: report([], { unresolved: false }) } };
    await press('Verificar conflitos');
    assert.equal(warning(), null);
    assert.doesNotMatch(document.body.textContent, /foi unido a outro contato/);
});

await test('conflicts: the matches are read on demand, and a reason takes the warning away', async () => {
    await open({ conflict_status: 'possible' });
    const rows = [hit({ contact_id: 9 }), hit({ source: 'case_client', case_id: 8, title: 'Inventário' })];
    const cleared = rows.map((row) => ({ ...row, cleared: true }));
    globalThis.__HTTP__ = {
        [`post ${CHECK}`]: { status: 'possible', report: report(rows) },
        [`post ${CLEAR}`]: { status: 'released', report: report(cleared, { can_clear: false }) },
    };
    await press('Verificar conflitos');
    const box = section('case-conflicts');
    assert.ok($('a[href="/erp/juridico/cases/8"]', box) && $('a[href="/erp/crm/contacts/9"]', box));
    assert.match(textOf(box), /O processo está salvo/);
    await press('Liberar conflitos', box);
    const reason = 'Partes homônimas, conferidas pelo documento.';
    await act(() => setValue($('dialog[open] textarea'), reason));
    await press('Registrar liberação', $('dialog[open]'));
    assert.deepEqual(calls().at(-1), ['post', CLEAR, { justification: reason, snapshot: 'lido' }]);
    assert.equal(warning(), null);
    assert.match(textOf(box), /Possíveis conflitos liberados com justificativa/);
});

await test('conflicts: a check that fails or finds nobody to compare is told, and the warning stays', async () => {
    await open({ conflict_status: 'incomplete' });
    globalThis.__HTTP__ = { [`post ${CHECK}`]: 500 };
    await press('Verificar conflitos');
    assert.match(textOf($('[role="alert"]', section('case-conflicts'))), /Não foi possível/);
    assert.match(warning(), /não concluída/);
    globalThis.__HTTP__ = { [`post ${CHECK}`]: { status: null, report: null } };
    await press('Verificar conflitos');
    assert.match(textOf(section('case-conflicts')), /Informe o cliente ou a parte contrária/);
});

await test('unreadable text: the page says so where the value would be, and never that there is none', async () => {
    const lost = 'Texto ilegível: fale com o suporte';
    await open({
        legal_case: { ...legalCase, title: lost, has_unreadable_text: true, case_number: null, opposing_party: null },
        portal_summary_unreadable: true,
    });
    assert.equal(textOf($('h1')), lost);
    const page = document.body.textContent;
    assert.match(page, /O texto deste processo está ilegível/);
    assert.match(page, /Número CNJ ilegível/);
    assert.match(page, /não são buscadas pelo número. Alguém precisa acompanhá-lo no tribunal/);
    assert.doesNotMatch(page, /Sem número CNJ/);
    assert.match(textOf(section('case-parties')), /Texto ilegível/);

    // The form of the summary starts empty: the words about the fault are nothing to save.
    await press('Configurar portal');
    const summary = $('#portal-status-summary');
    assert.equal(summary.value, '');
    assert.match(document.body.textContent, /Deixe em branco para mantê-lo/);
});

await test('unreadable text: only a judicial case speaks of its publications', async () => {
    await open({
        legal_case: { ...legalCase, case_type: 'extrajudicial', case_number: null, has_unreadable_text: true },
    });
    assert.match(document.body.textContent, /O texto deste processo está ilegível/);
    assert.doesNotMatch(document.body.textContent, /não são buscadas pelo número/);
});

await test('releasing a case after the secrecy was lifted: a refusal says why', async () => {
    const lifted = { is_sealed: true, can_lift_secrecy: true, secrecy_lifted_on: '2026-12-10' };
    await open({ confidentiality: { ...confidentiality, ...lifted } });
    const box = section('case-confidentiality');
    assert.equal($('[role="alert"]', box), null);
    await press('Liberar para o escritório', box);
    await answer('Sim, liberar');
    assert.deepEqual(calls(), [['post', '/erp/juridico/cases/5/liberacao']]);
    await act(() => globalThis.__INERTIA_POST_OPTIONS__.onError({ confirm: 'Não foi possível ler o texto.' }));
    assert.equal(textOf($('[role="alert"]', box)), 'Não foi possível ler o texto.');

    // The next try starts without the old reason.
    await press('Liberar para o escritório', box);
    await answer('Sim, liberar');
    assert.equal($('[role="alert"]', box), null);
});
