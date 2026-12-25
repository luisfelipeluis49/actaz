// Assisted court filing (#212): packages index, create dialog, package workflow states, dossier section, tokens.
import assert from 'node:assert/strict';
import { readdir, readFile } from 'node:fs/promises';
import { test } from 'node:test';

import { bundle, readRepoFile } from './support/bundle.mjs';
import { act, installDom, mount } from './support/dom.mjs';
import { setPage } from './support/inertia-stub.mjs';
import {
    ME,
    AUTH,
    FIRM,
    STATUSES,
    KINDS,
    ROLES,
    CASES,
    summary,
    REPORT,
    detail,
    CONFIRMED,
    PROFILE,
    ATTACHMENT,
    DOCS,
} from './support/filing-fixtures.mjs';

installDom();
const React = await import('react');
const alias = { '@inertiajs/react': 'tests/support/inertia-stub.mjs' };
const { default: IndexPage } = await bundle(
    'resources/js/pages/Erp/Law/FilingPackages/Index.tsx',
    'ui-filing-index',
    alias,
);
const { default: ShowPage } = await bundle(
    'resources/js/pages/Erp/Law/FilingPackages/Show.tsx',
    'ui-filing-show',
    alias,
);
const { default: DossierSection } = await bundle(
    'resources/js/components/law/filing/CaseFilingPackagesSection.tsx',
    'ui-filing-dossier',
    alias,
);
const h = React.createElement;

async function renderIndex(extra = {}) {
    installDom();
    const props = {
        firm: FIRM,
        packages: [],
        filters: { status: null, case_id: null },
        cases: CASES,
        petition_kinds: KINDS,
        statuses: STATUSES,
        can_manage: true,
        ...extra,
    };
    setPage({ url: '/erp/juridico/peticionamento', props: { auth: AUTH, ...props } });
    return mount(h(IndexPage, props));
}

async function renderShow(pkg = {}, extra = {}) {
    installDom();
    window.confirm = () => true;
    const props = {
        firm: FIRM,
        package: detail(pkg),
        court_profile: PROFILE,
        linked_deadline: null,
        attachments: [],
        available_documents: DOCS,
        attempts: [],
        attachment_roles: ROLES,
        can_manage: true,
        can_double_check: false,
        ...extra,
    };
    setPage({ url: `/erp/juridico/peticionamento/${props.package.id}`, props: { auth: AUTH, ...props } });
    return mount(h(ShowPage, props));
}

const calls = () => globalThis.__INERTIA_CALLS__;
const $ = (selector) => document.querySelector(selector);
const text = (selector) => $(selector)?.textContent ?? null;
const buttonByText = (label, root = document) =>
    [...root.querySelectorAll('button')].find((b) => b.textContent.trim() === label);
const dialog = () => $('dialog');

function setValue(element, value) {
    const proto = element.tagName === 'SELECT' ? window.HTMLSelectElement : window.HTMLInputElement;
    const own = element.tagName === 'TEXTAREA' ? window.HTMLTextAreaElement : proto;
    Object.getOwnPropertyDescriptor(own.prototype, 'value').set.call(element, value);
    element.dispatchEvent(new window.Event(element.tagName === 'SELECT' ? 'change' : 'input', { bubbles: true }));
}

await test('index: lists packages with court, kind, status, pre-check, double check and protocol', async () => {
    const packages = [
        summary(1),
        summary(2, {
            status: 'filed',
            status_label: 'Protocolado',
            preflight_passed: true,
            double_check_required: true,
            double_checked_at: '2026-12-19T12:00:00Z',
            protocol_number: 'PROT-2026-99',
        }),
        summary(3, { case_is_sealed: true, double_check_required: true }),
    ];
    await renderIndex({ packages });
    const row = (id) => $(`[data-package-id="${id}"]`);
    assert.match(row(1).textContent, /Pacote 1/);
    assert.match(row(1).textContent, /e-SAJ/);
    assert.match(row(1).textContent, /8\.26/);
    assert.match(row(1).textContent, /Manifestação/);
    assert.equal(row(1).querySelector('[data-filing-status]').textContent, 'Rascunho');
    assert.equal(row(1).querySelector('[data-preflight]').textContent, 'Pendente');
    assert.match(row(1).textContent, /Não exigida/);
    assert.equal(row(2).querySelector('[data-filing-status]').dataset.tone, 'success');
    assert.equal(row(2).querySelector('[data-double-check]').textContent, 'Concluída');
    assert.match(row(2).textContent, /PROT-2026-99/);
    assert.equal(row(3).querySelector('[data-double-check]').textContent, 'Aguardando');
    assert.match(row(3).textContent, /Segredo de justiça/);
    const open = row(2).querySelector('a[href="/erp/juridico/peticionamento/2"]');
    assert.equal(open?.textContent ?? null, 'Abrir');
    assert.equal(document.getElementById(open.getAttribute('aria-describedby'))?.textContent ?? null, 'Pacote 2');
});

await test('index: empty state, and filters apply as they change', async () => {
    await renderIndex({ filters: { status: 'confirmed', case_id: 11 } });
    assert.match(document.body.textContent, /Nenhum pacote de peticionamento encontrado/);
    const status = $('select[name="status"]');
    assert.equal(status.value, 'confirmed');
    assert.equal($('select[name="case_id"]').value, '11');
    await act(() => setValue(status, 'filed'));
    assert.deepEqual(calls(), [['get', '/erp/juridico/peticionamento', { status: 'filed', case_id: '11' }]]);
    await act(() => $('button[aria-label="Limpar filtros"]').click());
    assert.deepEqual(calls()[1], ['get', '/erp/juridico/peticionamento', {}]);
    assert.ok(
        Boolean($('nav a[href="/erp/juridico/peticionamento"]')),
        'sidebar shows Peticionamento with law.cases.view',
    );
});

await test('index: the create dialog is only for managers', async () => {
    await renderIndex({ can_manage: false });
    assert.equal(Boolean(buttonByText('Novo pacote de petição')), false);
});

await test('index: create dialog validates the case and posts the store payload', async () => {
    await renderIndex();
    await act(() => buttonByText('Novo pacote de petição').click());
    assert.ok(dialog().open);
    const field = (name) => dialog().querySelector(`[name="${name}"]`);
    await act(() => dialog().querySelector('form').requestSubmit());
    assert.deepEqual(calls(), []);
    assert.match(dialog().textContent, /Selecione o processo\./);
    await act(() => setValue(field('case_id'), '11'));
    await act(() => setValue(field('title'), '  Manifestação sobre laudo  '));
    await act(() => setValue(field('petition_kind'), 'manifestacao'));
    await act(() => setValue(field('classe_processual'), 'Procedimento comum'));
    await act(() => field('double_check_required').click());
    await act(() => dialog().querySelector('form').requestSubmit());
    assert.deepEqual(calls(), [
        [
            'post',
            '/erp/juridico/cases/11/peticionamento',
            {
                title: 'Manifestação sobre laudo',
                petition_kind: 'manifestacao',
                cnj_number: null,
                classe_processual: 'Procedimento comum',
                assunto_processual: null,
                notes: null,
                double_check_required: true,
            },
        ],
    ]);
});

await test('show draft: steps, court profile, attachments, attach form and pre-check', async () => {
    await renderShow({}, { attachments: [ATTACHMENT] });
    const steps = [...document.querySelectorAll('[data-step]')].map((li) => `${li.dataset.step}:${li.dataset.state}`);
    assert.deepEqual(steps, ['draft:current', 'preflight:pending', 'confirmation:pending', 'filing:pending']);
    assert.match(text('#filing-court') ?? '', /Tribunal e pré-checagem/);
    const court = $('section[aria-labelledby="filing-court"]').textContent;
    assert.match(court, /e-SAJ/);
    assert.match(court, /30 MB/);
    assert.match(court, /100 MB/);
    assert.match(court, /PDF, JPEG, PNG/);
    assert.match(court, /A pré-checagem ainda não foi executada/);
    assert.match(court, /Nenhum prazo vinculado/);
    const row = $('[data-attachment-id="31"]').textContent;
    assert.match(row, /Petição principal/);
    assert.match(row, /Petição assinada/);
    assert.match(row, /0123456789ab/);
    assert.match(row, /1 MB/);
    await act(() => buttonByText('Remover').click());
    await act(() => buttonByText('Remover', $('dialog[open]')).click());
    await act(() => buttonByText('Executar pré-checagem').click());
    assert.deepEqual(calls(), [
        ['delete', '/erp/juridico/peticionamento/5/anexos/31'],
        ['post', '/erp/juridico/peticionamento/5/pre-check'],
    ]);
    assert.equal(Boolean($('[data-filing="confirm-form"]')), false, 'no confirmation before the pre-check');
    assert.equal(Boolean($('[data-filing="receipt-form"]')), false);
    assert.match(document.body.textContent, /Execute e aprove a pré-checagem/);
});

await test('show draft: attaching posts an integer document id and a null blank label', async () => {
    await renderShow();
    const form = $('[data-filing="attach-form"]');
    await act(() => form.requestSubmit());
    assert.deepEqual(calls(), []);
    assert.match(form.textContent, /Selecione o documento do Cofre/);
    await act(() => setValue(form.querySelector('[name="vault_document_id"]'), '41'));
    await act(() => setValue(form.querySelector('[name="role"]'), 'petition'));
    await act(() => form.requestSubmit());
    assert.deepEqual(calls(), [
        ['post', '/erp/juridico/peticionamento/5/anexos', { vault_document_id: 41, role: 'petition', label: null }],
    ]);
});

await test('show ready: confirmation requires the explicit acknowledgement', async () => {
    await renderShow({
        status: 'ready_for_confirmation',
        preflight_passed: true,
        preflight_report: REPORT,
        revision: 3,
    });
    const checklist = $('[data-filing="checklist"]');
    assert.equal(checklist.querySelector('[data-check="cnj_valid"]').dataset.passed, 'true');
    assert.match(checklist.textContent, /Procuração anexada \(recomendado\)/);
    assert.doesNotMatch(document.body.textContent, /AGENTS\.md|esaj/, 'no internal names on the page (#432)');
    assert.match(document.body.textContent, /Sistema\s*e-SAJ/);
    const form = $('[data-filing="confirm-form"]');
    assert.match(form.textContent, /Declaro que revisei a petição, os anexos, o número CNJ e o tribunal de destino/);
    const double = form.querySelector('[name="double_check_required"]');
    assert.equal(double.disabled, false);
    await act(() => form.requestSubmit());
    assert.deepEqual(calls(), []);
    assert.match(form.querySelector('[role="alert"]')?.textContent ?? '', /declaração de revisão/);
    await act(() => form.querySelector('[name="acknowledge_content"]').click());
    await act(() => form.requestSubmit());
    assert.deepEqual(calls(), [
        [
            'post',
            '/erp/juridico/peticionamento/5/confirmar',
            { revision: 3, acknowledge_content: true, double_check_required: false },
        ],
    ]);
});

await test('show ready: an already-required double check is locked on', async () => {
    await renderShow({
        status: 'ready_for_confirmation',
        preflight_passed: true,
        preflight_report: REPORT,
        double_check_required: true,
        revision: 3,
    });
    const steps = [...document.querySelectorAll('[data-step]')].map((li) => li.dataset.step);
    assert.deepEqual(steps, ['draft', 'preflight', 'confirmation', 'doubleCheck', 'filing']);
    const form = $('[data-filing="confirm-form"]');
    const double = form.querySelector('[name="double_check_required"]');
    assert.equal(double.checked, true);
    assert.equal(double.disabled, true);
    assert.match(form.textContent, /não pode ser dispensada/);
    await act(() => form.querySelector('[name="acknowledge_content"]').click());
    await act(() => form.requestSubmit());
    assert.equal(calls()[0][2].double_check_required, true);
});

await test('show confirmed: the confirmer cannot approve their own double check', async () => {
    await renderShow(
        { ...CONFIRMED, confirmed_by_user_id: ME, double_check_required: true },
        { can_double_check: true },
    );
    assert.equal($('[data-step="doubleCheck"]').dataset.state, 'current');
    assert.equal(Boolean(buttonByText('Aprovar conferência (2ª pessoa)')), false);
    assert.match(text('[data-filing="double-check-blocked"]') ?? '', /Você confirmou este pacote/);
    assert.equal(Boolean($('[data-filing="receipt-form"]')), false, 'receipt waits for the double check');
    assert.match(document.body.textContent, /depois da conferência em 2ª pessoa/);
    assert.equal(Boolean($('[data-filing="confirm-form"]')), false);
});

await test('show confirmed: a second reviewer approves with the current revision', async () => {
    await renderShow({ ...CONFIRMED, double_check_required: true }, { can_double_check: true });
    assert.match(text('[data-filing="confirmation-record"]') ?? '', /Bruno Lima/);
    assert.match(text('[data-filing="confirmation-record"]') ?? '', /abcdef012345/);
    await act(() => buttonByText('Aprovar conferência (2ª pessoa)').click());
    assert.deepEqual(calls(), [['post', '/erp/juridico/peticionamento/5/conferencia']]);
});

await test('show confirmed: without double-check permission the reviewer waits', async () => {
    await renderShow({ ...CONFIRMED, double_check_required: true }, { can_double_check: false });
    assert.match(text('[data-filing="double-check-blocked"]') ?? '', /Aguardando a conferência/);
});

await test('show confirmed and checked: receipt upload posts multipart data and surfaces errors', async () => {
    const checked = {
        double_check_required: true,
        double_checked_by_user_id: 9,
        double_checked_by_name: 'Carla Dias',
        double_checked_at: '2026-12-19T13:00:00Z',
    };
    await renderShow({ ...CONFIRMED, ...checked });
    assert.match(text('[data-filing="double-check-record"]') ?? '', /Carla Dias/);
    assert.equal($('[data-step="filing"]').dataset.state, 'current');
    const form = $('[data-filing="receipt-form"]');
    assert.equal(form.getAttribute('enctype'), 'multipart/form-data');
    assert.equal(form.querySelector('[name="filed_at"]').type, 'datetime-local');
    assert.match(form.querySelector('[name="receipt"]').accept, /application\/pdf/);
    await act(() => form.requestSubmit());
    assert.deepEqual(calls(), []);
    assert.match(form.textContent, /Anexe o comprovante de protocolo/);
    const file = new window.File(['%PDF-1.7'], 'recibo.pdf', { type: 'application/pdf' });
    const input = form.querySelector('[name="receipt"]');
    Object.defineProperty(input, 'files', { value: [file], configurable: true });
    await act(() => input.dispatchEvent(new window.Event('change', { bubbles: true })));
    await act(() => setValue(form.querySelector('[name="protocol_number"]'), 'PROT-77'));
    await act(() => setValue(form.querySelector('[name="filed_at"]'), '2026-12-19T10:15'));
    await act(() => form.requestSubmit());
    const [method, url, payload] = calls()[0];
    assert.deepEqual([method, url], ['post', '/erp/juridico/peticionamento/5/protocolar']);
    assert.deepEqual(
        { ...payload, receipt: payload.receipt?.name },
        { revision: '4', protocol_number: 'PROT-77', filed_at: '2026-12-19T10:15', receipt: 'recibo.pdf' },
    );
});

await test('show confirmed: inline protocol errors and the reviewer cannot file', async () => {
    globalThis.__INERTIA_FORM_ERRORS__ = {
        protocol_number: 'Informe o número do protocolo.',
        status: 'Pacote alterado.',
    };
    try {
        await renderShow({ ...CONFIRMED });
        const form = $('[data-filing="receipt-form"]');
        assert.match(form.querySelector('[role="alert"]')?.textContent ?? '', /Informe o número do protocolo/);
    } finally {
        delete globalThis.__INERTIA_FORM_ERRORS__;
    }
    await renderShow({
        ...CONFIRMED,
        double_check_required: true,
        double_checked_by_user_id: ME,
        double_checked_at: '2026-12-19T13:00:00Z',
    });
    assert.equal(Boolean($('[data-filing="receipt-form"]')), false);
    assert.match(document.body.textContent, /Quem aprovou a conferência não pode registrar o protocolo/);
});

await test('show filed: protocol, timestamp, actor and receipt link; no mutation forms', async () => {
    const filed = {
        ...CONFIRMED,
        status: 'filed',
        status_label: 'Protocolado',
        protocol_number: 'PROT-2026-99',
        filed_by_user_id: ME,
        filed_by_name: 'Ana Souza',
        filed_at: '2026-12-19T13:15:00Z',
        receipt_download_url: '/erp/juridico/documentos/arquivos/77',
    };
    const attempts = [
        {
            id: 1,
            filer_channel: 'manual',
            actor_user_id: ME,
            actor_name: 'Ana Souza',
            status: 'submitted',
            error_code: null,
            receipt_sha256: 'feedfacecafebeef00',
            created_at: '2026-12-19T13:15:05Z',
        },
    ];
    await renderShow(filed, { attachments: [ATTACHMENT], attempts });
    const record = $('[data-filing="filed-record"]').textContent;
    assert.match(record, /PROT-2026-99/);
    assert.match(record, /19\/12\/2026 10:15/, 'filed_at in America/Sao_Paulo');
    assert.match(record, /Ana Souza/);
    assert.equal(
        $('[data-filing="receipt-download"]')?.getAttribute('href') ?? null,
        '/erp/juridico/documentos/arquivos/77',
    );
    assert.ok([...document.querySelectorAll('[data-step]')].every((li) => li.dataset.state === 'done'));
    for (const selector of ['attach-form', 'confirm-form', 'receipt-form']) {
        assert.equal(Boolean($(`[data-filing="${selector}"]`)), false, selector);
    }
    for (const label of ['Executar pré-checagem', 'Remover', 'Cancelar pacote']) {
        assert.equal(Boolean(buttonByText(label)), false, label);
    }
    const audit = $('[data-attempt-id="1"]').textContent;
    assert.match(audit, /Manual \(portal do tribunal\)/);
    assert.match(audit, /feedfacecafe/);
});

await test('show: cancel dialog posts the revision; linked deadline is display-only', async () => {
    const deadline = {
        id: 21,
        title: 'Réplica',
        fatal_deadline: '2026-12-22',
        soft_deadline: '2026-12-20',
        workflow_status: 'in_progress',
        workflow_label: 'Em andamento',
    };
    await renderShow({ deadline_id: 21, revision: 2 }, { linked_deadline: deadline });
    const box = $('[data-filing="deadline"]').textContent;
    assert.match(box, /Réplica/);
    assert.match(box, /22\/12\/2026/);
    assert.match(box, /20\/12\/2026/);
    assert.match(box, /motor determinístico/);
    assert.match(box, /\(Art\. 219 CPC\)/, 'the package is in the TJSP');
    await renderShow({ deadline_id: 21, court_code: '5.02' }, { linked_deadline: deadline });
    assert.match($('[data-filing="deadline"]').textContent, /\(Art\. 775 CLT\)/);
    await renderShow({ deadline_id: 21, revision: 2 }, { linked_deadline: deadline });
    await act(() => buttonByText('Cancelar pacote').click());
    assert.ok(dialog().open);
    await act(() => dialog().querySelector('[data-filing="cancel-confirm"]').click());
    assert.deepEqual(calls(), [['post', '/erp/juridico/peticionamento/5/cancelar']]);
});

await test('show: general workflow errors surface as a page alert; read-only users see no forms', async () => {
    await renderShow();
    assert.equal(text('[data-filing="errors"]'), null);
    installDom();
    setPage({ url: '/x', props: { auth: AUTH, errors: { confirmation: 'Pacote alterado após a confirmação.' } } });
    const props = {
        firm: FIRM,
        package: detail(),
        court_profile: PROFILE,
        linked_deadline: null,
        attachments: [],
        available_documents: [],
        attempts: [],
        attachment_roles: ROLES,
        can_manage: false,
        can_double_check: false,
    };
    await mount(h(ShowPage, props));
    assert.match(text('[data-filing="errors"]') ?? '', /Pacote alterado após a confirmação/);
    assert.match(document.body.textContent, /Nenhum documento anexado/);
    assert.equal(Boolean($('[data-filing="attach-form"]')), false);
    assert.equal(Boolean(buttonByText('Executar pré-checagem')), false);
});

await test('case dossier section: lists packages with links, empty state and view-all link', async () => {
    installDom();
    setPage({ url: '/erp/juridico/cases/11', props: { auth: AUTH } });
    const packages = [
        {
            id: 5,
            title: 'Pacote 5',
            petition_kind: 'recurso',
            petition_kind_label: 'Recurso',
            court_code: '8.26',
            court_system: 'esaj',
            status: 'filed',
            status_label: 'Protocolado',
            preflight_passed: true,
            double_check_required: false,
            protocol_number: 'PROT-1',
            filed_at: '2026-12-19T13:15:00Z',
            updated_at: '2026-12-19T13:15:00Z',
        },
    ];
    await mount(h(DossierSection, { caseId: 11, packages }));
    assert.equal(text('a[href="/erp/juridico/peticionamento/5"]'), 'Pacote 5');
    assert.match(text('[data-package-id="5"]') ?? '', /PROT-1/);
    assert.equal(text('a[href="/erp/juridico/peticionamento?case_id=11"]'), 'Ver todos os pacotes');
    installDom();
    await mount(h(DossierSection, { caseId: 11 }));
    assert.match(document.body.textContent, /Nenhum pacote de petição para este processo/);
});

await test('nav: Peticionamento sits in the Law section behind law.cases.view', async () => {
    const source = await readFile(readRepoFile('resources/js/layouts/erp/nav.ts'), 'utf8');
    assert.match(
        source,
        /label: filingText\.navLabel,\s*href: '\/erp\/juridico\/peticionamento',\s*permission: 'law\.cases\.view'/,
    );
});

const PALETTE =
    /\bslate-\d|\b(?:bg|text|border)-(?:white|black)\b|\b(?:gray|zinc|stone|red|amber|green|blue)-\d{2,3}\b/;

await test('static scan: filing sources use semantic tokens only', async () => {
    const dir = 'resources/js/components/law/filing';
    const files = (await readdir(readRepoFile(dir))).map((name) => `${dir}/${name}`);
    files.push(
        'resources/js/pages/Erp/Law/FilingPackages/Index.tsx',
        'resources/js/pages/Erp/Law/FilingPackages/Show.tsx',
        'resources/js/i18n/filingPackages.ts',
    );
    assert.ok(files.length >= 12);
    for (const file of files) {
        const source = await readFile(readRepoFile(file), 'utf8');
        assert.doesNotMatch(source, PALETTE, file);
    }
});

await test('list views mark unconfirmed protocols and show displays secondary protocol on reload', async () => {
    const unconfirmedRow = summary(5, {
        status: 'handoff_required',
        status_label: 'Ação manual necessária',
        protocol_number: 'PROT-UNC-44',
        protocol_unconfirmed: true,
    });
    const confirmedRow = summary(6, {
        status: 'filed',
        status_label: 'Protocolado',
        protocol_number: 'PROT-CONF-66',
        protocol_unconfirmed: false,
    });
    await renderIndex({ packages: [unconfirmedRow, confirmedRow] });
    const tableRowText = text('[data-package-id="5"]') ?? '';
    assert.match(tableRowText, /PROT-UNC-44/);
    assert.match(tableRowText, /não confirmado/);
    assert.doesNotMatch(text('[data-package-id="6"]') ?? '', /não confirmado/);

    installDom();
    setPage({ url: '/erp/juridico/cases/11', props: { auth: AUTH } });
    await mount(
        h(DossierSection, {
            caseId: 11,
            packages: [
                {
                    id: 5,
                    title: 'Pacote inconclusivo',
                    petition_kind: 'manifestacao',
                    petition_kind_label: 'Manifestação',
                    court_code: '5.02',
                    court_system: 'pje',
                    status: 'handoff_required',
                    status_label: 'Ação manual necessária',
                    preflight_passed: true,
                    double_check_required: false,
                    protocol_number: 'PROT-UNC-44',
                    protocol_unconfirmed: true,
                    filed_at: null,
                    updated_at: '2026-12-23T12:00:00Z',
                },
            ],
        }),
    );
    const dossierText = text('[data-package-id="5"]') ?? '';
    assert.match(dossierText, /PROT-UNC-44/);
    assert.match(dossierText, /não confirmado/);

    await renderShow(
        {
            ...CONFIRMED,
            status: 'handoff_required',
            status_label: 'Ação manual necessária',
            handoff_requires_court_check: true,
            protocol_number: 'PROT-FIRST-11',
            secondary_protocol_number: 'PROT-SECOND-22',
            protocol_unconfirmed: true,
        },
        {
            attempts: [
                {
                    id: 9,
                    filer_channel: 'pje_mni',
                    actor_user_id: ME,
                    actor_name: 'Ana Souza',
                    status: 'handoff_required',
                    error_code: 'unrecognized_court_status',
                    receipt_sha256: null,
                    created_at: '2026-12-23T12:00:00Z',
                },
            ],
            bot_filing: {
                available_channels: [],
                cloud_a3_available: false,
                actor_credentials: [],
                preferred_channel: null,
                unavailable_reason: 'disabled',
            },
        },
    );
    assert.match(text('[data-filing="bot-handoff"]') ?? '', /PROT-FIRST-11/);
    assert.match(text('[data-filing="bot-handoff"]') ?? '', /PROT-SECOND-22/);
    assert.match(text('[data-filing="handoff-protocol"]') ?? '', /PROT-FIRST-11/);
    assert.match(text('[data-filing="handoff-protocol"]') ?? '', /PROT-SECOND-22/);
    assert.match(text('[data-attempt-id="9"]') ?? '', /sem confirmação clara do resultado/);
});

await test('submitting poll pauses when hidden, avoids overlapping reloads, and stops on status change', async () => {
    installDom();
    let hidden = false;
    Object.defineProperty(document, 'hidden', { configurable: true, get: () => hidden });
    let tickFn = null;
    let cleared = 0;
    const origSetInterval = window.setInterval;
    const origClearInterval = window.clearInterval;
    window.setInterval = (fn) => {
        tickFn = fn;
        return 999;
    };
    window.clearInterval = (id) => {
        if (id === 999) cleared += 1;
    };
    const makeProps = (status, status_label) => ({
        firm: FIRM,
        package: detail({ ...CONFIRMED, status, status_label }),
        court_profile: PROFILE,
        linked_deadline: null,
        attachments: [],
        available_documents: DOCS,
        attempts: [],
        attachment_roles: ROLES,
        can_manage: true,
        can_double_check: false,
    });
    try {
        const subProps = makeProps('submitting', 'Protocolando');
        setPage({ url: '/erp/juridico/peticionamento/5', props: { auth: AUTH, ...subProps } });
        const view = await mount(h(ShowPage, subProps));
        assert.equal(typeof tickFn, 'function');
        const reloads = () => calls().filter(([m]) => m === 'reload');
        tickFn();
        assert.equal(reloads().length, 1);
        // Second tick while first reload hasn't called onFinish must not overlap.
        tickFn();
        assert.equal(reloads().length, 1);
        globalThis.__INERTIA_RELOAD_OPTIONS__.onFinish();
        // Hidden tab pauses polling.
        hidden = true;
        tickFn();
        assert.equal(reloads().length, 1);
        hidden = false;
        tickFn();
        assert.equal(reloads().length, 2);
        // Changing status away from submitting stops polling and clears interval.
        const filedProps = makeProps('filed', 'Protocolado');
        setPage({ url: '/erp/juridico/peticionamento/5', props: { auth: AUTH, ...filedProps } });
        await view.rerender(h(ShowPage, filedProps));
        assert.equal(cleared, 1, 'interval must be cleared when status leaves submitting');
        await view.unmount();
    } finally {
        window.setInterval = origSetInterval;
        window.clearInterval = origClearInterval;
    }
});
