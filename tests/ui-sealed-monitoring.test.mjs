// Sealed-case external monitoring opt-in (#204, Art. 189 CPC, ADR 0073): dossier panel, dialogs and the monitor list badge.
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { test } from 'node:test';

import { bundle, readRepoFile } from './support/bundle.mjs';
import { act, installDom, mount } from './support/dom.mjs';
import { setPage } from './support/inertia-stub.mjs';

installDom();
const React = await import('react');
const alias = { '@inertiajs/react': 'tests/support/inertia-stub.mjs' };
const { default: CaseMovements } = await bundle(
    'resources/js/components/law/CaseMovements.tsx',
    'ui-sealed-mon',
    alias,
);
const { default: MonitorPage } = await bundle(
    'resources/js/pages/Erp/Law/Monitoramento/Index.tsx',
    'ui-sealed-mon-page',
    alias,
);
const h = React.createElement;

const CASE_ID = 42;
const AUTH = { user: { name: 'Ana Souza', email: 'ana@escritorio.test' }, permissions: [], is_administrator: true };

const sealed = (extra = {}) => ({
    is_sealed: true,
    opted_in: false,
    opted_in_at: null,
    opted_in_by_name: null,
    reason: null,
    revoked_at: null,
    can_manage_opt_in: false,
    case_revision: 7,
    ...extra,
});

const section = (sealedMonitoring) => ({
    configured: true,
    monitor: null,
    movements: [],
    can_handle: true,
    can_manage: true,
    sealed_monitoring: sealedMonitoring,
});

async function renderCase(sealedMonitoring, submitErrors) {
    installDom();
    setPage({ url: `/erp/juridico/cases/${CASE_ID}`, props: { process_monitoring: section(sealedMonitoring) } });
    globalThis.__INERTIA_ERRORS__ = submitErrors;
    return mount(h(CaseMovements, { caseId: CASE_ID }));
}

const calls = () => globalThis.__INERTIA_CALLS__;
const panel = () => document.querySelector('[data-sealed-monitoring="panel"]');
const dialog = () => document.querySelector('dialog');
const buttonByText = (root, text) => [...root.querySelectorAll('button')].find((b) => b.textContent.trim() === text);
const submit = () => dialog().querySelector('button[type="submit"]').click();

function setValue(element, value) {
    Object.getOwnPropertyDescriptor(window.HTMLTextAreaElement.prototype, 'value').set.call(element, value);
    element.dispatchEvent(new window.Event('input', { bubbles: true }));
}

await test('non-sealed case: no sealed opt-in panel', async () => {
    await renderCase(sealed({ is_sealed: false }));
    assert.equal(panel(), null);
    assert.doesNotMatch(document.body.textContent, /Segredo de justiça/);
});

await test('sealed, not opted in, non-admin: informational note and no authorize button', async () => {
    await renderCase(sealed({ revoked_at: '10/12/2026 14:30' }));
    assert.match(panel().textContent, /Segredo de justiça — Monitoramento externo/);
    assert.match(panel().textContent, /apenas o número CNJ/);
    assert.match(panel().textContent, /Monitoramento externo não autorizado/);
    assert.match(panel().textContent, /10\/12\/2026 14:30/);
    const note = document.querySelector('[data-sealed-monitoring="admin-only"]');
    assert.match(note.textContent, /Somente um Administrador/);
    assert.equal(buttonByText(document, 'Autorizar monitoramento externo'), undefined);
});

await test('sealed, not opted in, admin: authorize dialog posts { reason, revision }', async () => {
    await renderCase(sealed({ can_manage_opt_in: true }));
    assert.equal(document.querySelector('[data-sealed-monitoring="admin-only"]'), null);
    await act(() => buttonByText(panel(), 'Autorizar monitoramento externo').click());
    assert.match(dialog().textContent, /número CNJ de 20 dígitos/);
    assert.match(dialog().textContent, /auditoria/);
    const reason = dialog().querySelector('textarea[name="reason"]');
    assert.equal(reason.required, true);
    await act(() => setValue(reason, 'Cliente pediu acompanhamento diário.'));
    await act(() => submit());
    assert.deepEqual(calls(), [
        [
            'post',
            `/erp/juridico/cases/${CASE_ID}/monitoramento-sigiloso/autorizar`,
            { reason: 'Cliente pediu acompanhamento diário.', revision: 7 },
        ],
    ]);
    assert.equal(dialog(), null, 'dialog closes on success');
});

await test('authorize dialog surfaces errors.reason and errors.revision as alerts', async () => {
    const errors = { reason: 'A justificativa deve ter entre 5 e 500 caracteres.', revision: 'O processo mudou.' };
    await renderCase(sealed({ can_manage_opt_in: true }), errors);
    await act(() => buttonByText(panel(), 'Autorizar monitoramento externo').click());
    await act(() => submit());
    const alerts = [...dialog().querySelectorAll('[role="alert"]')].map((node) => node.textContent);
    assert.ok(alerts.includes(errors.reason));
    assert.ok(alerts.includes(errors.revision));
    globalThis.__INERTIA_ERRORS__ = undefined;
});

await test('sealed, opted in, admin: audit metadata and revoke dialog posts to /revogar', async () => {
    const view = sealed({
        opted_in: true,
        opted_in_at: '18/12/2026 09:15',
        opted_in_by_name: 'Beatriz Gama',
        reason: 'Acompanhamento exigido pelo cliente.',
        can_manage_opt_in: true,
    });
    await renderCase(view);
    const text = panel().textContent;
    assert.match(text, /Monitoramento externo autorizado/);
    assert.match(text, /Beatriz Gama/);
    assert.match(text, /18\/12\/2026 09:15/);
    assert.match(text, /Acompanhamento exigido pelo cliente\./);
    await act(() => buttonByText(panel(), 'Revogar autorização').click());
    assert.match(dialog().textContent, /desliga imediatamente qualquer monitoramento ativo/);
    await act(() => submit());
    assert.deepEqual(calls(), [
        ['post', `/erp/juridico/cases/${CASE_ID}/monitoramento-sigiloso/revogar`, { reason: null, revision: 7 }],
    ]);
});

await test('sealed, opted in, non-admin: metadata shown without a revoke button', async () => {
    await renderCase(sealed({ opted_in: true, opted_in_by_name: 'Beatriz Gama', opted_in_at: '18/12/2026 09:15' }));
    assert.match(panel().textContent, /Beatriz Gama/);
    assert.equal(buttonByText(panel(), 'Revogar autorização'), undefined);
});

const monitor = (id, extra = {}) => ({
    id,
    legal_case_id: id + 100,
    case_label: `Processo ${id}`,
    tribunal: 'TJSP',
    provider: 'escavador',
    active: true,
    last_checked_at: null,
    last_error: null,
    consecutive_failures: 0,
    revision: 1,
    new_count: 0,
    is_sealed: false,
    sealed_monitoring_opted_in: false,
    ...extra,
});

await test('monitor list and candidate picker badge opted-in sealed cases', async () => {
    installDom();
    const props = {
        firm: { id: 1, name: 'Gamma Rogonçalves' },
        configured: true,
        monitors: [monitor(1), monitor(2, { is_sealed: true, sealed_monitoring_opted_in: true })],
        candidates: [
            { id: 10, label: 'Processo aberto', is_sealed: false, sealed_monitoring_opted_in: false },
            { id: 11, label: 'Processo sigiloso', is_sealed: true, sealed_monitoring_opted_in: true },
        ],
    };
    setPage({ url: '/erp/juridico/monitoramento', props: { auth: AUTH, ...props } });
    await mount(h(MonitorPage, props));
    const rows = [...document.querySelectorAll('#monitor-list-title ~ ul > li')];
    assert.equal(rows.length, 2);
    assert.doesNotMatch(rows[0].textContent, /Sigiloso · autorizado/);
    assert.match(rows[1].textContent, /Sigiloso · autorizado/);
    const options = [...document.querySelectorAll('option')].map((o) => o.textContent);
    assert.ok(options.includes('Processo sigiloso — Sigiloso · autorizado'));
    assert.ok(options.includes('Processo aberto'));
    assert.match(document.body.textContent, /só aparecem aqui depois que um Administrador autoriza/);
});

await test('static: semantic tokens only, no raw HTML injection', async () => {
    const files = [
        'resources/js/components/law/SealedMonitoringPanel.tsx',
        'resources/js/components/law/SealedMonitoringDialogs.tsx',
        'resources/js/components/law/CaseMovements.tsx',
        'resources/js/pages/Erp/Law/Monitoramento/Index.tsx',
    ];
    for (const file of files) {
        const source = await readFile(readRepoFile(file), 'utf8');
        assert.doesNotMatch(source, /\b(slate|gray|zinc|neutral|stone|blue|red|green|amber|yellow)-\d{2,3}\b/, file);
        assert.doesNotMatch(source, /\b(bg|text)-(white|black)\b/, file);
        assert.doesNotMatch(source, /dangerouslySetInnerHTML/, file);
    }
});
