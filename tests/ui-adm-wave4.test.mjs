// Wave 4 of #395: administration screens ask before destroying, send once and print one page title.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { act, installDom, mount } from './support/dom.mjs';
import { setPage } from './support/inertia-stub.mjs';

installDom();
const React = await import('react');
const h = React.createElement;
const alias = { '@inertiajs/react': 'tests/support/inertia-adm-stub.mjs' };
const load = async (path, name) =>
    (await bundle(`resources/js/pages/Erp/Adm/${path}`, `ui-adm4-${name}`, alias)).default;

const Users = await load('Users.tsx', 'users');
const Disposal = await load('DocumentDisposal.tsx', 'disposal');

const firm = { id: 1, name: 'Souza Advogados', crm_auto_distribution_enabled: false };

async function render(Page, props, flashed = {}) {
    installDom();
    setPage({ url: '/adm', props: { auth: { user: { id: 1, name: 'Ana' }, permissions: [] }, ...flashed } });
    return mount(h(Page, { firm, ...props }));
}

const sent = () => globalThis.__INERTIA_CALLS__.filter(([method]) => method !== 'visit');
const finish = () => act(() => globalThis.__INERTIA_OPTIONS__.onFinish());
const dialog = () => document.querySelector('dialog[open]');
const button = (text, root) =>
    [...root.querySelectorAll('button')].find((element) => element.textContent.trim() === text);
const press = (text, root) => act(() => button(text, root).click());

const member = {
    id: 4,
    user_id: 9,
    name: 'Bia Lima',
    email: 'bia@exemplo.com.br',
    profile_id: 2,
    profile_label: 'Colaborador',
    practice_areas: [],
    supervision_kind: null,
    supervisor_membership_id: null,
    active: true,
    status: 'ativo',
    removed: false,
    two_factor_enabled: false,
    last_accessed_at: null,
    invited_at: null,
    invite_expires_at: null,
    suspended_at: null,
    suspension_reason: null,
    revision: 3,
    oab_registrations: [{ id: 11, number: '123456', state: 'SP', kind: 'principal', active: true }],
};

const usersProps = {
    current_user_id: 1,
    can_manage_distribution: false,
    members: [member],
    profiles: [{ id: 2, name: 'Collaborator', label_pt: 'Colaborador', description: '', sod_conflicts: [] }],
    oab_sections: ['SP'],
    sod_rules: [],
    sod_overrides: [],
};

/** Cancel sends nothing; a yes sends once until the server answers. */
async function asksThenSendsOnce(open, confirmLabel, url) {
    await open();
    await press('Cancelar', dialog());
    assert.equal(sent().length, 0);

    await open();
    await press(confirmLabel, dialog());
    assert.deepEqual(sent(), [['delete', url, undefined]]);

    await open();
    if (dialog()) await press(confirmLabel, dialog());
    assert.equal(sent().length, 1, 'nothing is sent while the first request is on its way');

    await finish();
    await open();
    await press(confirmLabel, dialog());
    assert.equal(sent().length, 2, 'the guard opens again once the server has answered');
}

await test('removing an OAB registration asks and sends one request at a time', async () => {
    const view = await render(Users, usersProps);
    const registration = () =>
        [...view.container.querySelectorAll('li')].find((item) => item.textContent.includes('OAB/SP'));
    const remove = () => act(() => button('Remover', registration())?.click());
    await asksThenSendsOnce(remove, 'Remover', '/adm/oab/11');
});

await test('approving a disposal asks before deleting documents', async () => {
    const request = {
        id: 8,
        status: 'pending',
        reason: 'Prazo vencido',
        requested_by_name: 'Bia',
        can_decide: true,
        revision: 2,
        items: [{ document_id: 1, sha256: 'a'.repeat(64) }],
    };
    const view = await render(Disposal, { due_documents: [], requests: [request], terms: [], policies: [] });
    await press('Aprovar e eliminar', view.container);
    assert.equal(sent().length, 0);
    await press('Aprovar e eliminar', dialog());
    assert.deepEqual(sent(), [['post', '/adm/eliminacao-documentos/8/aprovar', { expected_revision: 2 }]]);
});

const INCIDENT = {
    id: 1,
    title: 'Notebook perdido',
    severity: 'alto',
    status: 'aberto',
    detected_at: '2026-12-01T12:00:00Z',
    relevant_risk: false,
    containment_measures: '',
    anpd_deadline_at: null,
    revision: 1,
};
const COMPUTATION = null;
const fiscal = {
    regime: null,
    tax_regime: '',
    revenue_recognition: 'caixa',
    iss_fixo: false,
    iss_rate_bps: null,
    reg_ap_ibscbs_sn: null,
    ibscbs_reduction: null,
};
const request = {
    id: 2,
    request_type: 'acesso',
    channel: 'manual',
    received_on: '2026-12-01',
    due_on: '2026-12-16',
    status: 'aberta',
    response_text: '',
    revision: 1,
};
const colors = { primary: '#0f3d33', accent: '#1f7a4f', surface: '#ffffff', text: '#10231d' };
const theme = { revision: 1, palette_key: 'custom', font_pair_key: 'a', colors, logo_url: null, favicon_url: null };

/** @type {[string, object][]} */
const PAGES = [
    ['Users', usersProps],
    ['Whatsapp', { connection: null }],
    [
        'PublicApi',
        {
            mcp: {
                enabled: false,
                can_manage: false,
                endpoint_path: '/mcp',
                scope_key: 'mcp:read',
                read_tool_count: 28,
            },
            tokens: [],
            available_scopes: [],
            webhooks: [],
            available_events: [],
            recent_deliveries: [],
        },
    ],
    ['LgpdRequests', { requests: [], contacts: [], today: '2026-12-22' }],
    ['LgpdRequestShow', { request, contact: null, events: [], deletion_preview: null }],
    ['LgpdGovernance', { governance: { revision: 1, needs_review: false } }],
    ['DocumentDisposal', { due_documents: [], requests: [], terms: [], policies: [] }],
    ['SecurityPolicy', { policy: { revision: 1, min_password_length: 8, anpd_notification_deadline_text: '' } }],
    ['SecurityPosture', { checks: [] }],
    ['AccessReview', { report: { members: [], dormant_days_threshold: 90 }, reviews: [] }],
    ['BreakGlass', { requests: [], access_logs: [], can_view_logs: true }],
    ['Incidents', { incidents: [INCIDENT], anpd_deadline_text: '3 dias úteis' }],
    ['IncidentShow', { incident: INCIDENT, events: [], anpd_deadline_text: '3 dias úteis' }],
    [
        'Impostos/Index',
        {
            month: '2027-06',
            current_month: '2027-10',
            fiscal,
            computation: COMPUTATION,
            computed_sha256: null,
            profile_revision: null,
            selected: null,
            confirmations: [],
            can_manage: false,
            can_export: false,
            can_confirm: false,
            rules_start: '2027-03-01',
            disclaimer: '',
        },
    ],
    ['Impostos/Config', { fiscal, profile: {}, disclaimer: '' }],
];

for (const [path, props] of PAGES) {
    await test(`${path} prints exactly one page title`, async () => {
        const Page = await load(`${path}.tsx`, `title-${path.replace('/', '-')}`);
        const view = await render(Page, props);
        assert.equal(view.container.querySelectorAll('h1').length, 1);
    });
}

/* SiteIdentity needs a whole identity and theme; its title comes from the same layout. */
await test('SiteIdentity prints exactly one page title', async () => {
    const Page = await load('SiteIdentity.tsx', 'title-site');
    installDom();
    setPage({ url: '/adm/site-identity', props: { auth: {}, siteIdentity: { missing: [] } } });
    const identity = { registrations: [], ai_monthly_tokens_used: 0, ai_max_tier: 'standard' };
    const view = await mount(
        h(Page, { firm_id: 1, firm_name: 'Souza', identity, theme, theme_presets: [], font_pair_presets: [] }),
    );
    assert.equal(view.container.querySelectorAll('h1').length, 1);
});

await test('a save far down the page is answered in view: a toast, or the error scrolled to', async () => {
    const top = () => document.querySelector('main');
    await render(Users, usersProps, { status: 'Perfil atualizado.' });
    const answers = [...document.querySelectorAll('[role="status"]')].filter((e) => /atualizado/.test(e.textContent));
    assert.equal(answers.length, 1);
    assert.ok(!top().contains(answers[0]), 'not a line at the top of the page');

    installDom();
    const shown = [];
    window.HTMLElement.prototype.scrollIntoView = function () {
        shown.push(this.textContent);
    };
    setPage({
        url: '/adm',
        props: { auth: { user: null, permissions: [] }, errors: { member: 'Outra pessoa mudou.' } },
    });
    await mount(h(Users, { firm, ...usersProps }));
    assert.equal(top().querySelector('[role="alert"]').textContent, 'Outra pessoa mudou.');
    assert.deepEqual(shown, ['Outra pessoa mudou.']);
});
