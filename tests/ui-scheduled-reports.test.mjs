// Scheduled report delivery by e-mail (#222): schedule list, manager and recipient actions, form payload and failures.
import assert from 'node:assert/strict';
import { readdir, readFile } from 'node:fs/promises';
import { test } from 'node:test';

import { bundle, readRepoFile } from './support/bundle.mjs';
import { act, installDom, mount } from './support/dom.mjs';
import { setPage } from './support/inertia-stub.mjs';

installDom();
const React = await import('react');
const alias = { '@inertiajs/react': 'tests/support/inertia-stub.mjs' };
const { default: Page } = await bundle('resources/js/pages/Erp/Relatorios/Index.tsx', 'ui-sched-page', alias);
const fmt = await bundle('resources/js/components/erp/relatorios/schedule-format.ts', 'ui-sched-format');
const h = React.createElement;

const ALL_PERMISSIONS = ['relatorios.ver', 'exportar.dados', 'finance.view', 'jurimetria.ver'];
const USER = { name: 'Ana Souza', email: 'ana@escritorio.test' };
let AUTH = { user: USER, permissions: ALL_PERMISSIONS, is_administrator: false };
const TABS = ['kpis', 'tarefas', 'financeiro', 'conversao', 'perdas', 'exito'];
const MEMBERS = [
    { id: 7, name: 'Ana Souza' },
    { id: 8, name: 'Bruno Lima' },
    { id: 9, name: 'Carla Dias' },
];

const run = (id, extra = {}) => ({
    id,
    run_for_date: '2026-12-19',
    status: 'enqueued',
    recipients_enqueued: 2,
    recipients_skipped: 0,
    last_error: null,
    created_at: '2026-12-19T10:30:05Z',
    ...extra,
});

const schedule = (id, extra = {}) => ({
    id,
    name: `Agendamento ${id}`,
    report_tab: 'kpis',
    frequency: 'weekly',
    day_of_week: 1,
    day_of_month: null,
    period_months: 12,
    responsible_user_id: null,
    paused_at: null,
    last_run_at: null,
    next_run_at: '2026-12-21T10:30:00Z',
    last_error: null,
    recipients: [{ user_id: 7, name: 'Ana Souza', unsubscribed_at: null }],
    is_current_user_recipient: false,
    current_user_unsubscribed: false,
    recent_runs: [],
    ...extra,
});

const FAILURE = {
    id: 31,
    category: 'scheduled_report',
    status: 'failed',
    attempts: 5,
    max_attempts: 5,
    last_error: 'SMTP 550 mailbox bruno@escritorio.test unavailable',
    updated_at: '2026-12-19T13:00:00Z',
};

async function renderPage(extra = {}, shared = {}) {
    installDom();
    const props = {
        firm: { name: 'Escritório Teste' },
        tabs: TABS,
        tab: 'kpis',
        filters: { de: '2026-01', ate: '2026-12', responsavel: null },
        members: MEMBERS,
        report: { metrics: [], columns: [{ label: 'Membro', format: 'text' }], rows: [] },
        can_manage_schedules: true,
        scheduled_reports: [],
        schedule_outbox_failures: [],
        ...extra,
    };
    setPage({ url: '/erp/relatorios', props: { auth: AUTH, ...props, ...shared } });
    return mount(h(Page, props));
}

const section = () => document.querySelector('[data-schedule="section"]');
const card = (id) => document.querySelector(`[data-schedule-id="${id}"]`);
const buttons = (root) => [...root.querySelectorAll('button')];
const buttonByText = (root, text) => buttons(root).find((b) => b.textContent.trim() === text);
const dialog = () => document.querySelector('dialog');
const calls = () => globalThis.__INERTIA_CALLS__;

function setValue(element, value) {
    const proto = element.tagName === 'SELECT' ? window.HTMLSelectElement : window.HTMLInputElement;
    Object.getOwnPropertyDescriptor(proto.prototype, 'value').set.call(element, value);
    element.dispatchEvent(new window.Event(element.tagName === 'SELECT' ? 'change' : 'input', { bubbles: true }));
}

const field = (name) => dialog().querySelector(`[name="${name}"]`);
const recipientBox = (id) => dialog().querySelector(`input[name="recipient_user_ids"][value="${id}"]`);
const submit = () => dialog().querySelector('button[type="submit"]').click();

await test('manager view: lists schedules with pt-BR cadence, period, status, dates and recipients', async () => {
    const items = [
        schedule(1, {
            responsible_user_id: 8,
            last_run_at: '2026-12-14T10:30:02Z',
            recipients: [
                { user_id: 7, name: 'Ana Souza', unsubscribed_at: null },
                { user_id: 8, name: 'Bruno Lima', unsubscribed_at: '2026-12-15T12:00:00Z' },
            ],
            recent_runs: [run(3, { status: 'partial', recipients_skipped: 1, last_error: 'falha para c@x.test' })],
        }),
        schedule(2, { frequency: 'monthly', day_of_week: null, day_of_month: 5, period_months: 1, paused_at: 'x' }),
        schedule(4, { frequency: 'daily', day_of_week: null, report_tab: 'financeiro' }),
    ];
    await renderPage({ scheduled_reports: items });
    assert.equal(section().querySelector('h2').textContent, 'Entregas agendadas por e-mail');
    const first = card(1).textContent;
    assert.match(first, /Semanal · Segunda-feira às 07:30/);
    assert.match(first, /Últimos 12 meses/);
    assert.match(first, /Ativo/);
    assert.match(first, /21\/12\/2026 07:30/, 'next run in America/Sao_Paulo');
    assert.match(first, /14\/12\/2026 07:30/, 'last run in America/Sao_Paulo');
    assert.match(first, /Responsável\s*Bruno Lima/);
    assert.match(first, /Bruno Lima \(inscrição cancelada\)/);
    assert.ok(card(1).querySelector('[data-unsubscribed="true"][data-tone="neutral"]'), 'unsubscribed stays neutral');
    const runsTable = card(1).querySelector('table');
    assert.match(runsTable.querySelector('caption').textContent, /Envios recentes de Agendamento 1/);
    assert.match(runsTable.textContent, /19\/12\/2026/, 'civil run date is not shifted a day back');
    assert.match(runsTable.textContent, /Parcial/);
    assert.match(runsTable.textContent, /\[e-mail oculto\]/);
    assert.doesNotMatch(runsTable.textContent, /c@x\.test/);
    assert.match(card(2).textContent, /Mensal · dia 5 às 07:30/);
    assert.match(card(2).textContent, /Último mês/);
    assert.match(card(2).textContent, /Pausado/);
    assert.match(card(4).textContent, /Diário às 07:30/);
    assert.match(card(4).textContent, /Financeiro/);
    assert.ok(buttonByText(section(), 'Novo agendamento'));
    const edit = buttonByText(card(1), 'Editar');
    assert.equal(document.getElementById(edit.getAttribute('aria-describedby')).textContent, 'Agendamento 1');
});

await test('tab permissions: hidden tabs in the form and no manager actions on schedules the user cannot manage', async () => {
    AUTH = { user: USER, permissions: ['relatorios.ver', 'exportar.dados'], is_administrator: true };
    try {
        await renderPage({ scheduled_reports: [schedule(1), schedule(2, { report_tab: 'financeiro' })] });
        assert.ok(buttonByText(card(1), 'Editar'));
        for (const label of ['Editar', 'Pausar', 'Excluir']) {
            assert.equal(buttonByText(card(2), label), undefined, label);
        }
        await act(() => buttonByText(section(), 'Novo agendamento').click());
        const options = [...field('report_tab').options].map((o) => o.value);
        assert.deepEqual(options, ['kpis', 'tarefas', 'conversao', 'perdas']);
    } finally {
        AUTH = { user: USER, permissions: ALL_PERMISSIONS, is_administrator: false };
    }
});

await test('create form: client validation blocks an empty submit and shows alerts', async () => {
    await renderPage();
    await act(() => buttonByText(section(), 'Novo agendamento').click());
    assert.ok(dialog().open);
    assert.match(dialog().textContent, /membros internos ativos/);
    await act(() => submit());
    assert.deepEqual(calls(), []);
    const alerts = [...dialog().querySelectorAll('[role="alert"]')].map((a) => a.textContent);
    assert.ok(alerts.includes('Informe um nome para o agendamento.'));
    assert.ok(alerts.includes('Selecione ao menos um destinatário ativo do escritório.'));
    await act(() => setValue(field('period_months'), '40'));
    await act(() => submit());
    assert.ok([...dialog().querySelectorAll('[role="alert"]')].some((a) => /entre 1 e 36/.test(a.textContent)));
});

await test('create form: POSTs the exact numeric payload', async () => {
    await renderPage();
    await act(() => buttonByText(section(), 'Novo agendamento').click());
    assert.deepEqual(
        [...field('report_tab').options].map((o) => o.value),
        TABS,
    );
    await act(() => setValue(field('name'), '  Resumo mensal  '));
    await act(() => setValue(field('report_tab'), 'tarefas'));
    await act(() => setValue(field('frequency'), 'monthly'));
    assert.equal(field('day_of_week'), null, 'weekday hidden for monthly');
    await act(() => setValue(field('day_of_month'), '5'));
    await act(() => setValue(field('period_months'), '6'));
    await act(() => setValue(field('responsible_user_id'), '8'));
    await act(() => recipientBox(7).click());
    await act(() => recipientBox(9).click());
    await act(() => submit());
    assert.deepEqual(calls(), [
        [
            'post',
            '/erp/relatorios/agendamentos',
            {
                name: 'Resumo mensal',
                report_tab: 'tarefas',
                frequency: 'monthly',
                day_of_week: null,
                day_of_month: 5,
                period_months: 6,
                responsible_user_id: 8,
                recipient_user_ids: [7, 9],
            },
        ],
    ]);
});

await test('create form: responsible is disabled and sent as null for tabs without it', async () => {
    await renderPage();
    await act(() => buttonByText(section(), 'Novo agendamento').click());
    await act(() => setValue(field('name'), 'Financeiro semanal'));
    await act(() => setValue(field('responsible_user_id'), '8'));
    await act(() => setValue(field('report_tab'), 'financeiro'));
    assert.equal(field('responsible_user_id').disabled, true);
    await act(() => recipientBox(8).click());
    await act(() => submit());
    const [, , payload] = calls()[0];
    assert.deepEqual(payload, {
        name: 'Financeiro semanal',
        report_tab: 'financeiro',
        frequency: 'weekly',
        day_of_week: 1,
        day_of_month: null,
        period_months: 12,
        responsible_user_id: null,
        recipient_user_ids: [8],
    });
});

await test('server validation errors from the form surface inline as alerts', async () => {
    globalThis.__INERTIA_FORM_ERRORS__ = {
        recipient_user_ids: 'Todos os destinatários devem ser membros ativos do escritório.',
    };
    try {
        await renderPage();
        await act(() => buttonByText(section(), 'Novo agendamento').click());
        const alert = dialog().querySelector('fieldset [role="alert"]');
        assert.match(alert.textContent, /membros ativos/);
        assert.ok(dialog().querySelector('fieldset').getAttribute('aria-describedby').includes(alert.id));
    } finally {
        delete globalThis.__INERTIA_FORM_ERRORS__;
    }
});

await test('edit form: prefilled, drops departed recipients, PATCHes the schedule', async () => {
    const departed = { user_id: 99, name: 'Ex-membro', unsubscribed_at: null };
    const item = schedule(5, {
        report_tab: 'exito',
        responsible_user_id: 9,
        recipients: [{ user_id: 8, name: 'Bruno Lima', unsubscribed_at: '2026-12-01T00:00:00Z' }, departed],
    });
    await renderPage({ scheduled_reports: [item] });
    await act(() => buttonByText(card(5), 'Editar').click());
    assert.equal(field('name').value, 'Agendamento 5');
    assert.equal(field('day_of_week').value, '1');
    await act(() => setValue(field('day_of_week'), '5'));
    await act(() => submit());
    assert.deepEqual(calls(), [
        [
            'patch',
            '/erp/relatorios/agendamentos/5',
            {
                name: 'Agendamento 5',
                report_tab: 'exito',
                frequency: 'weekly',
                day_of_week: 5,
                day_of_month: null,
                period_months: 12,
                responsible_user_id: 9,
                recipient_user_ids: [8],
            },
        ],
    ]);
});

await test('manager actions: pause, resume and confirmed delete hit the exact endpoints', async () => {
    await renderPage({ scheduled_reports: [schedule(1), schedule(2, { paused_at: '2026-12-18T12:00:00Z' })] });
    assert.equal(buttonByText(card(1), 'Retomar'), undefined);
    await act(() => buttonByText(card(1), 'Pausar').click());
    await act(() => buttonByText(card(2), 'Retomar').click());
    await act(() => buttonByText(card(1), 'Excluir').click());
    assert.match(dialog().textContent, /Agendamento 1/);
    assert.deepEqual(calls(), [
        ['post', '/erp/relatorios/agendamentos/1/pausar'],
        ['post', '/erp/relatorios/agendamentos/2/retomar'],
    ]);
    await act(() => buttonByText(dialog(), 'Excluir').click());
    assert.deepEqual(calls().at(-1), ['delete', '/erp/relatorios/agendamentos/1']);
});

await test('recipient view: no manager controls, self-service unsubscribe and resubscribe', async () => {
    const subscribed = schedule(1, { is_current_user_recipient: true });
    const optedOut = schedule(2, { is_current_user_recipient: true, current_user_unsubscribed: true });
    await renderPage({ can_manage_schedules: false, scheduled_reports: [subscribed, optedOut] });
    for (const label of ['Novo agendamento', 'Editar', 'Pausar', 'Retomar', 'Excluir']) {
        assert.equal(buttonByText(section(), label), undefined, label);
    }
    assert.match(card(1).textContent, /Você recebe este relatório por e-mail\./);
    assert.match(card(2).textContent, /Você cancelou sua inscrição/);
    assert.equal(buttonByText(card(1), 'Reinscrever'), undefined);
    await act(() => buttonByText(card(1), 'Cancelar inscrição').click());
    await act(() => buttonByText(card(2), 'Reinscrever').click());
    assert.deepEqual(calls(), [
        ['post', '/erp/relatorios/agendamentos/1/cancelar-inscricao'],
        ['post', '/erp/relatorios/agendamentos/2/reinscrever'],
    ]);
});

await test('section is hidden for a viewer with no schedules, failures or manage permission', async () => {
    await renderPage({ can_manage_schedules: false });
    assert.equal(section(), null);
    await renderPage({
        can_manage_schedules: false,
        scheduled_reports: undefined,
        schedule_outbox_failures: undefined,
    });
    assert.equal(section(), null, 'missing props are tolerated');
    await renderPage();
    assert.match(section().textContent, /Nenhum agendamento cadastrado\./);
});

await test('delivery failures: solid table with pt-BR labels and masked errors; hidden when empty', async () => {
    await renderPage({ can_manage_schedules: false, schedule_outbox_failures: [FAILURE] });
    const failures = document.querySelector('[data-schedule="failures"]');
    assert.equal(failures.dataset.surface, 'solid');
    assert.equal(failures.querySelector('h3').textContent, 'Falhas recentes de entrega');
    const table = failures.querySelector('table');
    const headers = [...table.querySelectorAll('th')].map((th) => th.textContent);
    assert.deepEqual(headers, ['Situação', 'Tentativas', 'Erro', 'Atualizado em']);
    assert.match(table.textContent, /Falhou/);
    assert.match(table.textContent, /5\/5/);
    assert.match(table.textContent, /\[e-mail oculto\]/);
    assert.doesNotMatch(table.textContent, /bruno@escritorio\.test/);
    assert.match(table.textContent, /19\/12\/2026 10:00/);
    await renderPage();
    assert.equal(document.querySelector('[data-schedule="failures"]'), null);
});

await test('flash status renders as a polite status banner', async () => {
    await renderPage({}, { status: 'Agendamento salvo.' });
    const banner = document.querySelector('[role="status"]');
    assert.equal(banner.textContent, 'Agendamento salvo.');
});

await test('format helpers: payload numbers, civil dates and cadence', () => {
    assert.equal(fmt.formatCivilDate('2026-12-01'), '01/12/2026');
    assert.equal(fmt.formatCivilDate('bad'), '—');
    assert.equal(
        fmt.cadenceSummary({ frequency: 'weekly', day_of_week: 0, day_of_month: null }),
        'Semanal · Domingo às 07:30',
    );
    const data = { name: 'x', report_tab: 'kpis', frequency: 'daily', day_of_week: '3', day_of_month: '9' };
    const payload = fmt.toPayload({ ...data, period_months: '', responsible_user_id: '', recipient_user_ids: [7] });
    assert.deepEqual(payload, {
        name: 'x',
        report_tab: 'kpis',
        frequency: 'daily',
        day_of_week: null,
        day_of_month: null,
        period_months: 0,
        responsible_user_id: null,
        recipient_user_ids: [7],
    });
    assert.ok(fmt.validateSchedule(payload).period_months, 'empty period is rejected client-side');
});

await test('static: semantic tokens only, no raw palette colors and no raw HTML injection', async () => {
    const dir = 'resources/js/components/erp/relatorios/';
    const names = (await readdir(readRepoFile(dir))).filter((n) => /^Schedule|^schedule-/.test(n));
    const files = [
        ...names.map((n) => dir + n),
        'resources/js/pages/Erp/Relatorios/Index.tsx',
        'resources/js/i18n/relatorios.ts',
    ];
    assert.ok(names.length >= 7);
    for (const file of files) {
        const source = await readFile(readRepoFile(file), 'utf8');
        assert.doesNotMatch(source, /\bslate-/, file);
        assert.doesNotMatch(
            source,
            /\b(gray|zinc|neutral|stone|red|orange|amber|yellow|lime|green|emerald|teal|cyan|sky|blue|indigo|violet|purple|fuchsia|pink|rose)-\d{2,3}\b/,
            file,
        );
        assert.doesNotMatch(source, /\b(bg|text)-(white|black)\b/, file);
        assert.doesNotMatch(source, /dangerouslySetInnerHTML/, file);
        assert.doesNotMatch(source, /\[#[0-9a-fA-F]{3,8}\]|['"]#[0-9a-fA-F]{3,8}['"]|\b(rgb|hsl|oklch)\(/, file);
    }
});
