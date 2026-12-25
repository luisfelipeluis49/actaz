// Certificate Custody Vault (#359): firm A1 opt-in, Cloud A3 / A1 enrollment, revoke, usage trail,
// the automated PJe filing panel on the package page, nav entry and design tokens.
import assert from 'node:assert/strict';
import { readdir, readFile } from 'node:fs/promises';
import { test } from 'node:test';

import { bundle, readRepoFile } from './support/bundle.mjs';
import { act, installDom, mount } from './support/dom.mjs';
import { setPage } from './support/inertia-stub.mjs';
import { actorCredential, botFiling, credential, credentialsProps, usageLog } from './support/credential-fixtures.mjs';
import { AUTH, CONFIRMED, DOCS, FIRM, ME, OTHER, PROFILE, ROLES, detail } from './support/filing-fixtures.mjs';

installDom();
const React = await import('react');
const alias = { '@inertiajs/react': 'tests/support/inertia-stub.mjs' };
const { default: CredentialsPage } = await bundle(
    'resources/js/pages/Erp/Law/FilingCredentials/Index.tsx',
    'ui-credentials-index',
    alias,
);
const { default: ShowPage } = await bundle(
    'resources/js/pages/Erp/Law/FilingPackages/Show.tsx',
    'ui-credentials-show',
    alias,
);
const { default: AnswerNotSaved } = await bundle(
    'resources/js/pages/Erp/Law/FilingPackages/AnswerNotSaved.tsx',
    'ui-credentials-not-saved',
    alias,
);
const { erpLayoutFor, registerShell } = await bundle('resources/js/layouts/erp/layoutFor.ts', 'ui-credentials-layout');
const h = React.createElement;

let activeMount = null;

async function resetMount() {
    if (activeMount) {
        await activeMount.unmount();
        activeMount = null;
    }
}

async function renderCredentials(extra = {}) {
    await resetMount();
    installDom();
    const props = credentialsProps(extra);
    setPage({ url: '/erp/juridico/certificados', props: { auth: AUTH, ...props } });
    activeMount = await mount(h(CredentialsPage, props));
    return activeMount;
}

async function renderShow(pkg = {}, extra = {}) {
    await resetMount();
    installDom();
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
    activeMount = await mount(h(ShowPage, props));
    return activeMount;
}

const calls = () => globalThis.__INERTIA_CALLS__;
const $ = (selector) => document.querySelector(selector);
const text = (selector) => $(selector)?.textContent ?? null;
const buttonByText = (label, root = document) =>
    [...root.querySelectorAll('button')].find((b) => b.textContent.trim() === label);
const openDialog = () => [...document.querySelectorAll('dialog')].find((d) => d.open);
const submitOpen = () => act(() => openDialog().querySelector('form').requestSubmit());

function setValue(element, value) {
    const proto =
        element.tagName === 'SELECT'
            ? window.HTMLSelectElement
            : element.tagName === 'TEXTAREA'
              ? window.HTMLTextAreaElement
              : window.HTMLInputElement;
    Object.getOwnPropertyDescriptor(proto.prototype, 'value').set.call(element, value);
    element.dispatchEvent(new window.Event(element.tagName === 'SELECT' ? 'change' : 'input', { bubbles: true }));
}

async function fill(root, values) {
    for (const [name, value] of Object.entries(values)) {
        await act(() => setValue(root.querySelector(`[name="${name}"]`), value));
    }
}

await test('opt-in: an admin enables A1 custody only after acknowledging the terms', async () => {
    await renderCredentials();
    assert.match(text('[data-cred="opt-in-state"]') ?? '', /Desabilitada para o escritório/);
    assert.equal(Boolean($('[data-cred="opt-in-readonly"]')), false);
    await act(() => buttonByText('Habilitar custódia A1').click());
    assert.ok(Boolean(openDialog()));
    await submitOpen();
    assert.deepEqual(calls(), []);
    assert.match(openDialog().textContent, /Confirme a ciência dos termos de custódia/);
    await act(() => openDialog().querySelector('[name="acknowledged"]').click());
    await submitOpen();
    assert.deepEqual(calls(), [
        ['post', '/erp/juridico/certificados/a1-opt-in', { enabled: true, acknowledged: true }],
    ]);
});

await test('opt-in: an admin disables custody without an acknowledgement', async () => {
    await renderCredentials({ firm_a1_custody_enabled: true, firm_a1_opted_in_at: '2026-12-19T13:00:00Z' });
    assert.match(text('[data-cred="opt-in-state"]') ?? '', /Habilitada para o escritório.*19\/12\/2026/);
    await act(() => buttonByText('Desabilitar custódia A1').click());
    assert.equal(Boolean(openDialog().querySelector('[name="acknowledged"]')), false);
    await submitOpen();
    assert.deepEqual(calls(), [
        ['post', '/erp/juridico/certificados/a1-opt-in', { enabled: false, acknowledged: false }],
    ]);
});

await test('opt-in: non-admins only read the firm state', async () => {
    await renderCredentials({ is_admin: false, firm_a1_custody_enabled: true });
    assert.match(text('[data-cred="opt-in-readonly"]') ?? '', /Somente o administrador do escritório/);
    assert.equal(Boolean(buttonByText('Habilitar custódia A1')), false);
    assert.equal(Boolean(buttonByText('Desabilitar custódia A1')), false);
});

const CLOUD_FIELDS = {
    provider: 'vidaas',
    label: '  e-CPF Ana  ',
    subject_cn: 'ANA SOUZA:12345678900',
    oab_masked: 'SP ***456',
    expires_at: '2027-06-30',
    credential_ref: 'ref-abc',
};

await test('cloud A3: shown as unavailable by default and copy never promises live PJe filing', async () => {
    await renderCredentials();
    assert.match(text('[data-enroll="cloud_a3"]') ?? '', /Indisponível no momento/);
    assert.match(text('[data-cred="cloud-a3-unavailable"]') ?? '', /conta de integrador em um provedor/);
    assert.equal(Boolean(buttonByText('Cadastrar A3 em nuvem')), false);
    assert.match(document.body.textContent, /protocolo automatizado no PJe ainda não está disponível/i);
    assert.match(document.body.textContent, /não serão usados até que o canal seja habilitado/i);
    assert.match(document.body.textContent, /não será usado até que o canal seja habilitado/i);
});

await test('cloud A3: when available, enrollment requires explicit consent and posts the signHash payload', async () => {
    await renderCredentials({ cloud_a3_available: true });
    assert.match(text('[data-enroll="cloud_a3"]') ?? '', /Recomendado/);
    await act(() => buttonByText('Cadastrar A3 em nuvem').click());
    const dialog = openDialog();
    await submitOpen();
    assert.match(dialog.textContent, /Selecione o provedor Cloud A3/);
    await fill(dialog, CLOUD_FIELDS);
    await submitOpen();
    assert.deepEqual(calls(), []);
    assert.match(dialog.textContent, /É obrigatório aceitar o termo de consentimento/);
    await act(() => dialog.querySelector('[name="consent_accepted"]').click());
    await submitOpen();
    assert.deepEqual(calls(), [
        [
            'post',
            '/erp/juridico/certificados/cloud-a3',
            {
                provider: 'vidaas',
                label: 'e-CPF Ana',
                subject_cn: 'ANA SOUZA:12345678900',
                oab_masked: 'SP ***456',
                issuer_cn: null,
                serial_number: null,
                expires_at: '2027-06-30T23:59',
                credential_ref: 'ref-abc',
                consent_accepted: true,
                consent_version: '2026-12-19.v1',
            },
        ],
    ]);
});

await test('A1: enrollment is blocked until the firm admin opts in', async () => {
    await renderCredentials({ firm_a1_custody_enabled: false });
    assert.match(text('[data-cred="a1-disabled"]') ?? '', /administrador do escritório precisa habilitá-la/);
    assert.equal(Boolean(buttonByText('Cadastrar certificado A1')), false);
    await renderCredentials({ can_enroll: false, firm_a1_custody_enabled: true });
    assert.equal(Boolean(buttonByText('Cadastrar A3 em nuvem')), false);
    assert.equal(Boolean(buttonByText('Cadastrar certificado A1')), false);
});

function chooseFile(input, file) {
    Object.defineProperty(input, 'files', { value: [file], configurable: true });
    input.dispatchEvent(new window.Event('change', { bubbles: true }));
}

await test('A1: inspects e-CPF for confirmation before storing and posts confirmed_fingerprint', async () => {
    await renderCredentials({ firm_a1_custody_enabled: true });
    await act(() => buttonByText('Cadastrar certificado A1').click());
    const dialog = openDialog();
    const form = dialog.querySelector('form');
    assert.equal(form.getAttribute('enctype'), 'multipart/form-data');
    assert.equal(dialog.querySelector('[name="subject_cn"]'), null, 'holder comes from cert, never typed');
    assert.equal(dialog.querySelector('[name="expires_at"]'), null, 'expiry comes from cert, never typed');
    const pin = dialog.querySelector('[name="pin"]');
    assert.equal(pin.getAttribute('type'), 'password');
    assert.equal(pin.getAttribute('autocomplete'), 'off');
    assert.equal(dialog.querySelector('[name="pfx"]').getAttribute('accept'), '.pfx,.p12');
    assert.match(dialog.textContent, /Até 64 KB/);
    await fill(dialog, { label: 'A1 Ana', pin: 's3cr3t' });
    const file = new File([new Uint8Array(16)], 'ana.pfx', { type: 'application/x-pkcs12' });
    await act(() => chooseFile(dialog.querySelector('[name="pfx"]'), file));

    const origFetch = globalThis.fetch;
    globalThis.fetch = async (url) => {
        assert.equal(url, '/erp/juridico/certificados/a1/inspecionar');
        return {
            ok: true,
            status: 200,
            json: async () => ({
                holder_cn: 'DRA ANA SOUZA',
                cpf_masked: '***.***.***-25',
                issuer_cn: 'AC ICP-BRASIL',
                serial_number: 'SN-2026',
                not_before: '2026-01-01T00:00:00Z',
                not_after: '2028-12-31T23:59:59Z',
                fingerprint_sha256: 'fp-abc-123',
            }),
        };
    };
    try {
        await act(() => dialog.querySelector('[data-cred="a1-inspect-btn"]').click());
        const summary = dialog.querySelector('[data-cred="a1-inspected"]');
        assert.ok(Boolean(summary));
        assert.match(summary.textContent, /DRA ANA SOUZA/);
        assert.match(summary.textContent, /\*\*\*\.\*\*\*\.\*\*\*-25/);
        await submitOpen();
        assert.deepEqual(calls(), []);
        assert.match(dialog.textContent, /É obrigatório aceitar o termo de consentimento/);
        await act(() => dialog.querySelector('[name="consent_accepted"]').click());
        await submitOpen();
        assert.equal(calls().length, 1);
        const [method, url, payload] = calls()[0];
        assert.deepEqual([method, url], ['post', '/erp/juridico/certificados/a1']);
        assert.equal(payload.pfx, file);
        const { pfx: _pfx, ...fields } = payload;
        assert.deepEqual(fields, {
            label: 'A1 Ana',
            pin: 's3cr3t',
            consent_accepted: 'true',
            consent_version: '2026-12-19.v1',
            confirmed_fingerprint: 'fp-abc-123',
        });
    } finally {
        globalThis.fetch = origFetch;
    }
    const source = await readFile(readRepoFile('resources/js/components/law/credentials/A1EnrollDialog.tsx'), 'utf8');
    assert.match(source, /forceFormData: true/);
});

const inspectReply = (holder_cn) => ({
    ok: true,
    status: 200,
    json: async () => ({
        holder_cn,
        cpf_masked: '***.***.***-25',
        issuer_cn: null,
        serial_number: 'SN',
        not_before: '2026-01-01T00:00:00Z',
        not_after: '2028-12-31T23:59:59Z',
        fingerprint_sha256: 'fp',
    }),
});

await test('A1 dialog: closing forgets the password and file, and a late reading is ignored', async () => {
    await renderCredentials({ firm_a1_custody_enabled: true });
    const open = async () => {
        await act(() => buttonByText('Cadastrar certificado A1').click());
        return openDialog();
    };
    const pfx = () => new File([new Uint8Array(16)], 'ana.pfx', { type: 'application/x-pkcs12' });
    const origFetch = globalThis.fetch;
    const answers = [];
    globalThis.fetch = () => new Promise((resolve) => answers.push(resolve));
    try {
        let dialog = await open();
        await fill(dialog, { pin: 's3cr3t' });
        await act(() => chooseFile(dialog.querySelector('[name="pfx"]'), pfx()));
        await act(() => dialog.querySelector('[data-cred="a1-inspect-btn"]').click());
        assert.equal(answers.length, 1);
        await act(() => buttonByText('Cancelar', dialog).click());
        dialog = await open();
        assert.equal(dialog.querySelector('[name="pin"]').value, '');
        await act(async () => answers[0](inspectReply('OUTRA PESSOA')));
        assert.equal(Boolean(dialog.querySelector('[data-cred="a1-inspected"]')), false);
        // The old file is gone too: reading again asks for one and sends nothing.
        await act(() => dialog.querySelector('[data-cred="a1-inspect-btn"]').click());
        assert.equal(answers.length, 1);
        assert.match(dialog.textContent, /Selecione o arquivo \.pfx ou \.p12/);
    } finally {
        globalThis.fetch = origFetch;
    }
});

await test('A1 dialog: cannot be closed while the certificate is being stored', async () => {
    await renderCredentials({ firm_a1_custody_enabled: true });
    await act(() => buttonByText('Cadastrar certificado A1').click());
    await fill(openDialog(), { pin: 's3cr3t' });
    globalThis.__INERTIA_PROCESSING__ = true;
    try {
        await fill(openDialog(), { label: 'A1 Ana' });
        const cancel = buttonByText('Cancelar', openDialog());
        assert.equal(cancel.disabled, true);
        await act(() => openDialog().dispatchEvent(new window.Event('cancel', { cancelable: true })));
        assert.equal(openDialog().querySelector('[name="pin"]').value, 's3cr3t');
    } finally {
        globalThis.__INERTIA_PROCESSING__ = false;
    }
});

async function renderNotSaved(extra = {}) {
    await resetMount();
    installDom();
    // The server sends this page without the shared props.
    setPage({ url: '/erp/juridico/peticionamento/7', props: {} });
    const props = {
        package_id: 7,
        may_have_been_sent: true,
        accepted: false,
        protocol_number: null,
        secondary_protocol_number: null,
        court_filed_at: null,
        court_message: null,
        kept_on_disk: false,
        ...extra,
    };
    activeMount = await mount(h(AnswerNotSaved, props));
    return text('[role="alert"]') ?? '';
}

await test('an answer that could not be saved is shown with its numbers and what to do next', async () => {
    const accepted = await renderNotSaved({
        accepted: true,
        protocol_number: '5021234-11.2026.4.03.6100',
        court_filed_at: '2026-01-16T02:50:00Z',
        kept_on_disk: true,
    });
    assert.match(accepted, /15\/01\/2026 23:50/, 'the time of the court, in Brasília');
    assert.equal(document.querySelectorAll('h1').length, 1, 'the page brings its own heading');
    const shell = () => null;
    registerShell(shell);
    assert.equal(erpLayoutFor('Erp/Law/FilingPackages/Show'), shell);
    assert.equal(erpLayoutFor('Erp/Law/FilingPackages/AnswerNotSaved'), undefined, 'the shell needs shared props');
    assert.match(accepted, /5021234-11\.2026\.4\.03\.6100/);
    assert.match(document.body.textContent, /tenta registrar o número/);
    assert.match(document.body.textContent, /Confira nos autos antes de enviar novamente/);
    assert.ok(Boolean($('a[href="/erp/juridico/peticionamento/7"]')));

    await renderNotSaved({
        protocol_number: 'P-1',
        secondary_protocol_number: 'P-2',
        court_message: 'Petição recebida com ressalva',
    });
    assert.match(document.body.textContent, /Ele aparece só nesta página/);
    assert.doesNotMatch(document.body.textContent, /tenta registrar o número/, 'no promise the server cannot keep');
    assert.match(document.body.textContent, /P-1/);
    assert.match(document.body.textContent, /P-2/);
    assert.match(document.body.textContent, /Petição recebida com ressalva/);
});

await test('an answer that could not be saved never says that nothing was sent when something may have been', async () => {
    await renderNotSaved();
    assert.doesNotMatch(document.body.textContent, /nada foi enviado/i);
    assert.match(document.body.textContent, /Confira nos autos/);

    await renderNotSaved({ may_have_been_sent: false });
    assert.match(document.body.textContent, /nada foi enviado/i);
});

await test('CPF: without one on file the member cannot open the A1 form, and the administrator records it', async () => {
    await renderCredentials({ is_admin: false, firm_a1_custody_enabled: true, own_cpf_on_file: false });
    assert.match(text('[data-cred="a1-cpf-missing"]') ?? '', /Peça a um administrador/);
    assert.equal(Boolean(buttonByText('Cadastrar certificado A1')), false);
    assert.equal(Boolean($('[data-cred="member-cpf-form"]')), false);

    const member_cpfs = [
        { user_id: ME, name: 'Ana Souza', cpf_masked: '***.***.***-25' },
        { user_id: OTHER, name: 'Bruno Lima', cpf_masked: null },
    ];
    await renderCredentials({ firm_a1_custody_enabled: true, member_cpfs });
    assert.ok(Boolean(buttonByText('Cadastrar certificado A1')));
    assert.match(text(`[data-member-cpf="${ME}"]`) ?? '', /\*\*\*\.\*\*\*\.\*\*\*-25/);
    assert.match(text(`[data-member-cpf="${OTHER}"]`) ?? '', /Não registrado/);

    const form = $('[data-cred="member-cpf-form"]');
    await fill(form, { user_id: String(OTHER), cpf: '529.982.247-25' });
    await act(() => form.dispatchEvent(new window.Event('submit', { bubbles: true, cancelable: true })));
    const [method, url] = calls().at(-1);
    assert.deepEqual([method, url], ['post', '/erp/juridico/certificados/cpf']);
});

await test('package page: a second court number and the reason of a discarded send can be read', async () => {
    await renderShow({
        status: 'filed',
        protocol_number: 'P-1',
        secondary_protocol_number: 'P-2',
        other_court_numbers: ['P-3'],
        court_checked_at: '2026-12-19T13:00:00Z',
        court_check_reason: 'Consultei os autos e a petição não consta.',
    });
    const notice = text('[data-filing="other-court-numbers"]') ?? '';
    assert.match(notice, /P-2, P-3/);
    assert.match(notice, /mais de uma vez/);
    assert.match(text('[data-filing="court-check-record"]') ?? '', /a petição não consta/);
});

await test('package page: after a discard no text speaks of a registered number', async () => {
    await renderShow({ status: 'confirmed', protocol_number: null, other_court_numbers: ['P-3'] });
    const notice = text('[data-filing="other-court-numbers"]') ?? '';
    assert.match(notice, /P-3/);
    assert.match(notice, /não tem número registrado/);
    assert.doesNotMatch(notice, /diferente do registrado/);
});

await test('package page: the form starts with the date and time the court gave', async () => {
    const waiting = {
        ...CONFIRMED,
        status: 'handoff_required',
        protocol_number: 'P-1',
        court_filed_at: '2026-01-16T02:50:00Z',
    };
    await renderShow({ ...waiting, protocol_unconfirmed: false });
    assert.equal($('input[name="filed_at"]')?.value, '2026-01-15T23:50');
    assert.match(document.body.textContent, /informado pelo tribunal/);

    await renderShow({ ...waiting, protocol_unconfirmed: true });
    assert.equal($('input[name="filed_at"]')?.value, '', 'nor the number nor its time is taken for granted');
});

await test('table: metadata only, revoke dialog posts to the revoke route', async () => {
    const credentials = [
        credential(9),
        credential(10, { status: 'revoked', status_label: 'Revogado', revoked_at: '2026-12-19T14:00:00Z' }),
        credential(11, { can_revoke: false, kind: 'a1_pfx', kind_label: 'Certificado A1 (Custódia)' }),
    ];
    await renderCredentials({ credentials });
    const row = (id) => $(`[data-credential-id="${id}"]`);
    assert.match(row(9).textContent, /Certificado A3 em Nuvem/);
    assert.match(row(9).textContent, /BirdID/);
    assert.match(row(9).textContent, /SP \*\*\*456/);
    assert.match(row(9).textContent, /30\/06\/2027/);
    assert.equal(row(9).querySelector('[data-cred-status]')?.dataset.tone ?? null, 'success');
    assert.equal(row(10).querySelector('[data-cred-status]')?.textContent ?? null, 'Revogado');
    assert.equal(Boolean(buttonByText('Revogar e expurgar', row(10))), false);
    assert.equal(Boolean(buttonByText('Revogar e expurgar', row(11))), false);
    await act(() => buttonByText('Revogar e expurgar', row(9)).click());
    assert.match(openDialog().textContent, /eliminado do cofre e não pode ser recuperado/);
    await act(() => openDialog().querySelector('[data-cred="revoke-confirm"]').click());
    assert.deepEqual(calls(), [['post', '/erp/juridico/certificados/9/revogar']]);
});

await test('homologation panel: admin-only, clearly marked as test, posts to isolated homologation route', async () => {
    await renderCredentials({ is_admin: false, homologation_enabled: true });
    assert.equal(Boolean($('[data-cred="homologation-warning"]')), false);

    await renderCredentials({ is_admin: true, homologation_enabled: false, homologation_courts: [] });
    assert.match(text('[data-cred="homologation-warning"]') ?? '', /ambiente de teste.*nenhum processo real/i);
    assert.match(text('[data-cred="homologation-warning"]') ?? '', /o tribunal recebe o certificado.*o seu CPF/i);
    assert.ok(Boolean($('[data-cred="homologation-disabled"]')));
    assert.equal(Boolean($('[data-cred="homologation-form"]')), false);

    await renderCredentials({
        is_admin: true,
        homologation_enabled: true,
        homologation_courts: [
            { court_code: '5.02', court_name: 'TRT2 (Homologação)', instance: 'first', enabled: true },
        ],
        credentials: [credential(77, { user_id: ME, kind: 'a1_pfx', status: 'active', label: 'A1 Teste' })],
    });
    const form = $('[data-cred="homologation-form"]');
    assert.ok(Boolean(form));
    await act(() => form.requestSubmit());
    assert.deepEqual(calls(), [
        [
            'post',
            '/erp/juridico/certificados/homologacao',
            { court_code: '5.02', instance: 'first', credential_id: 77 },
        ],
    ]);
});

await test('usage trail: renders actions, outcomes and package links; empty states', async () => {
    const usage_logs = [
        usageLog(1),
        usageLog(2, {
            action: 'mni_auth',
            action_label: 'Autenticação MNI',
            outcome: 'denied',
            court_code: '5.02',
            filing_package_id: 5,
            actor_label: null,
        }),
    ];
    await renderCredentials({ usage_logs });
    const row = (id) => $(`[data-usage-id="${id}"]`);
    assert.match(row(1).textContent, /Credencial cadastrada/);
    assert.equal(row(1).querySelector('[data-usage-outcome]')?.textContent ?? null, 'Sucesso');
    assert.match(row(2).textContent, /Autenticação MNI/);
    assert.match(row(2).textContent, /5\.02/);
    assert.equal(row(2).querySelector('[data-usage-outcome]')?.dataset.tone ?? null, 'warning');
    assert.equal(row(2).querySelector('a')?.getAttribute('href') ?? null, '/erp/juridico/peticionamento/5');
    assert.equal(Boolean(row(1).querySelector('a')), false);
    await renderCredentials();
    assert.match(document.body.textContent, /Nenhum certificado cadastrado/);
    assert.match(document.body.textContent, /Nenhum uso registrado/);
    assert.match(text('[data-cred="security"]') ?? '', /signHash/);
    assert.match(text('[data-cred="security"]') ?? '', /Nenhum CAPTCHA é resolvido/);
});

const READY = { ...CONFIRMED, confirmed_by_user_id: ME, confirmed_by_name: 'Ana Souza' };

await test('bot panel: offers only runnable MNI channel and never offers browser channel', async () => {
    await renderShow(READY, {
        bot_filing: botFiling({ available_channels: ['pje_mni', 'pje_browser'] }),
    });
    const panel = $('section[aria-labelledby="filing-bot"]');
    assert.ok(Boolean(panel));
    assert.match(text('[data-filing="bot-guardrail"]') ?? '', /confira no tribunal antes de tentar de novo/);
    assert.match(text('[data-filing="bot-channels"]') ?? '', /PJe MNI 2\.2\.2/);
    assert.doesNotMatch(panel.textContent, /Navegador Controlado/);
    const creds = $('[data-filing="bot-credentials"]');
    assert.match(creds.querySelector('[data-credential-id="42"]')?.textContent ?? '', /Opt-in/);
    const form = $('[data-filing="bot-form"]');
    assert.equal(form.querySelector('[name="channel"]').value, 'pje_mni');
    await act(() => buttonByText('Protocolar automaticamente').click());
    assert.deepEqual(calls(), [
        [
            'post',
            '/erp/juridico/peticionamento/5/protocolar-bot',
            { channel: 'pje_mni', credential_id: 42, revision: 4 },
        ],
    ]);
    assert.ok(Boolean($('[data-filing="receipt-form"]')), 'assisted filing stays available below');
});

await test('bot panel: unavailable channels explain assisted filing in plain text without offering automatic filing', async () => {
    const bot = botFiling({ available_channels: [], actor_credentials: [] });
    await renderShow(READY, { bot_filing: bot });
    assert.match(text('[data-filing="bot-disabled"]') ?? '', /portal do tribunal.*Cofre/);
    assert.equal(Boolean($('[data-filing="bot-form"]')), false);
    assert.equal(Boolean(buttonByText('Protocolar automaticamente')), false);
    await renderShow({ ...CONFIRMED, confirmed_by_user_id: OTHER }, { bot_filing: botFiling() });
    assert.match(text('section[aria-labelledby="filing-bot"]') ?? '', /Súmula 115 STJ/);
    assert.equal(Boolean($('[data-filing="bot-form"]')), false);
    await renderShow({}, { bot_filing: botFiling({ actor_credentials: [actorCredential(42, { kind: 'a1_pfx' })] }) });
    assert.match(text('section[aria-labelledby="filing-bot"]') ?? '', /Disponível depois da confirmação/);
    await renderShow({ ...READY, status: 'submitting' }, { bot_filing: bot });
    assert.match(document.body.textContent, /confira no tribunal antes de protocolar de novo/i);
    assert.doesNotMatch(document.body.textContent, /protocole a petição/i);
    assert.equal(Boolean($('[data-filing="receipt-form"]')), false);
    await renderShow(READY);
    assert.equal(Boolean($('section[aria-labelledby="filing-bot"]')), false);
});

await test('court-check flag blocks re-filing cues with NO channels across confirmed, draft, and handoff_required', async () => {
    const noChannels = botFiling({ available_channels: [], actor_credentials: [] });
    for (const status of ['confirmed', 'draft', 'handoff_required']) {
        await renderShow({ ...READY, status, handoff_requires_court_check: true }, { bot_filing: noChannels });
        assert.match(document.body.textContent, /confira no tribunal antes de protocolar de novo/i, status);
        assert.doesNotMatch(document.body.textContent, /protocole a petição/i, status);
        assert.equal(Boolean($('[data-filing="bot-form"]')), false, status);
        assert.ok(Boolean($('[data-filing="court-check-form"]')), `court check form on ${status}`);
        if (status !== 'draft') {
            assert.ok(Boolean($('[data-filing="receipt-form"]')), `receipt form on ${status}`);
        }
    }
    for (const status of ['confirmed', 'draft', 'handoff_required']) {
        await renderShow(
            { ...READY, status, handoff_requires_court_check: true, protocol_number: 'MNI-SAVED-999' },
            { bot_filing: noChannels },
        );
        assert.match(text('[data-filing="handoff-protocol"]') ?? '', /MNI-SAVED-999/, status);
        assert.equal(Boolean($('[data-filing="court-check-form"]')), false, status);
        assert.doesNotMatch(document.body.textContent, /protocole a petição/i, status);
    }
    assert.equal($('[data-filing="receipt-form"] [name="protocol_number"]').value, 'MNI-SAVED-999');
});

await test('court-check clearance on cancelled package, case-level handoff block, audit display, and system channel label', async () => {
    const noChannels = botFiling({ available_channels: [], actor_credentials: [] });
    await renderShow({ ...READY, status: 'cancelled', handoff_requires_court_check: true }, { bot_filing: noChannels });
    const checkForm = $('[data-filing="court-check-form"]');
    assert.ok(Boolean(checkForm));
    await act(() => checkForm.querySelector('[name="confirmed_absent"]').click());
    await act(() => checkForm.requestSubmit());
    assert.deepEqual(calls(), [
        [
            'post',
            '/erp/juridico/peticionamento/5/confirmar-conferencia-tribunal',
            { revision: 4, confirmed_absent: true },
        ],
    ]);

    await renderShow(
        {
            ...READY,
            status: 'ready_for_confirmation',
            confirmed_at: null,
            case_unresolved_handoff: { package_id: 99, status: 'cancelled', protocol_number: null },
        },
        { bot_filing: noChannels },
    );
    assert.ok(Boolean($('[data-filing="case-unresolved-handoff"]')));
    assert.equal(Boolean($('[data-filing="confirm-form"]')), false);
    assert.doesNotMatch(document.body.textContent, /protocole a petição/i);

    await renderShow(
        {
            ...READY,
            court_checked_by_user_id: ME,
            court_checked_by_name: 'Ana Souza',
            court_checked_at: '2026-12-22T18:30:00Z',
        },
        {
            bot_filing: noChannels,
            attempts: [
                {
                    id: 7,
                    filer_channel: 'system',
                    actor_user_id: null,
                    actor_name: null,
                    status: 'handoff_required',
                    error_code: 'submitting_stalled_timeout',
                    receipt_sha256: null,
                    created_at: '2026-12-22T18:10:00Z',
                },
            ],
        },
    );
    assert.match(text('[data-filing="court-check-record"]') ?? '', /Ana Souza.*22\/12\/2026 15:30/);
    assert.match(text('[data-attempt-id="7"]') ?? '', /Recuperação automática \(sistema\)/);
});

await test('review round 3: hides cancel with saved protocol, allows legacy cancelled recovery, no abaixo without receipt form, own notice over other-package notice', async () => {
    const noChannels = botFiling({ available_channels: [], actor_credentials: [] });

    // Cancel button is hidden on flagged package with saved protocol; savedProtocolNotice drops "falha ao arquivar".
    await renderShow(
        { ...READY, status: 'handoff_required', handoff_requires_court_check: true, protocol_number: 'MNI-PROTO-1' },
        { bot_filing: noChannels },
    );
    assert.equal(Boolean(buttonByText('Cancelar pacote')), false);
    assert.doesNotMatch(text('[data-filing="handoff-protocol"]') ?? '', /falha ao arquivar/i);
    assert.match(text('[data-filing="handoff-protocol"]') ?? '', /anexe o comprovante abaixo/i);

    // Legacy cancelled + flagged + saved protocol renders receipt form for recovery and hides court-check form.
    await renderShow(
        { ...READY, status: 'cancelled', handoff_requires_court_check: true, protocol_number: 'MNI-LEGACY-2' },
        { bot_filing: noChannels },
    );
    assert.equal(Boolean(buttonByText('Cancelar pacote')), false);
    assert.equal(Boolean($('[data-filing="court-check-form"]')), false);
    assert.ok(Boolean($('[data-filing="receipt-form"]')));
    assert.match(text('[data-filing="handoff-protocol"]') ?? '', /MNI-LEGACY-2/);

    // S4: draft + flagged + saved protocol renders receipt form for managers so two flagged packages never deadlock.
    await renderShow(
        { ...READY, status: 'draft', handoff_requires_court_check: true, protocol_number: 'MNI-DRAFT-3' },
        { bot_filing: noChannels },
    );
    assert.ok(Boolean($('[data-filing="receipt-form"]')));

    // When no receipt form is drawn (draft without protocol, or read-only), "abaixo" receipt cues never appear.
    for (const [label, pkg, extra] of [
        ['draft-flagged', { ...READY, status: 'draft', handoff_requires_court_check: true }, {}],
        [
            'draft-protocol-readonly',
            { ...READY, status: 'draft', handoff_requires_court_check: true, protocol_number: 'MNI-DRAFT-3' },
            { can_manage: false },
        ],
        [
            'handoff-readonly',
            { ...READY, status: 'handoff_required', handoff_requires_court_check: true, protocol_number: 'MNI-RO-4' },
            { can_manage: false },
        ],
    ]) {
        await renderShow(pkg, { bot_filing: noChannels, ...extra });
        assert.equal(Boolean($('[data-filing="receipt-form"]')), false, label);
        assert.doesNotMatch(document.body.textContent, /comprovante abaixo/i, label);
    }

    // When this package's own flag AND another package's handoff are both set, BotFilingPanel shows THIS package's notice above its own court-check form.
    await renderShow(
        {
            ...READY,
            status: 'handoff_required',
            handoff_requires_court_check: true,
            case_unresolved_handoff: { package_id: 99, status: 'handoff_required', protocol_number: null },
        },
        { bot_filing: noChannels },
    );
    assert.ok(Boolean($('[data-filing="court-check-form"]')));
    assert.match(text('[data-filing="bot-handoff"]') ?? '', /envio anterior não teve confirmação conclusiva/i);
    assert.doesNotMatch(text('[data-filing="bot-handoff"]') ?? '', /outro pacote/i);

    // AttemptsPanel translates known error codes to pt-BR and formats unknown codes cleanly.
    await renderShow(READY, {
        bot_filing: noChannels,
        attempts: [
            {
                id: 11,
                filer_channel: 'pje_mni',
                actor_user_id: ME,
                actor_name: 'Ana Souza',
                status: 'handoff_required',
                error_code: 'late_reply_on_filed_package',
                receipt_sha256: 'aabbccdd1122',
                created_at: '2026-12-22T18:10:00Z',
            },
            {
                id: 12,
                filer_channel: 'pje_mni',
                actor_user_id: ME,
                actor_name: 'Ana Souza',
                status: 'failed',
                error_code: 'custom_tribunal_err_99',
                receipt_sha256: null,
                created_at: '2026-12-22T18:12:00Z',
            },
        ],
    });
    const knownRow = text('[data-attempt-id="11"]') ?? '';
    assert.match(knownRow, /Resposta tardia com outro protocolo em pacote já protocolado/);
    assert.doesNotMatch(knownRow, /late_reply_on_filed_package/);
    const unknownRow = text('[data-attempt-id="12"]') ?? '';
    assert.match(unknownRow, /Erro no protocolo \(custom_tribunal_err_99\)/);
});

await test('pre-launch refusals (#457): initial petition, unknown instance, and appeal explain assisted filing before confirm', async () => {
    const draftPkg = { ...READY, status: 'draft', confirmed_at: null, confirmed_by_user_id: null };
    const cases = [
        ['initial_petition_unsupported', /Petição inicial.*dados básicos.*protocolo automatizado/i],
        ['instance_unknown', /instância do processo.*não está informada/i],
        ['case_on_appeal', /instância ou fase recursal/i],
        ['instance_unsupported', /instância ou fase recursal/i],
    ];
    for (const [reason, pattern] of cases) {
        await renderShow(draftPkg, {
            bot_filing: botFiling({ available_channels: [], actor_credentials: [], unavailable_reason: reason }),
        });
        assert.match(text('[data-filing="bot-disabled"]') ?? '', pattern, reason);
        assert.equal(Boolean($('[data-filing="bot-form"]')), false, reason);
        assert.equal(Boolean(buttonByText('Protocolar automaticamente')), false, reason);
    }
});

await test('pre-launch review (#458): unconfirmed protocol UI, submitting polling, and confirmation court+instance', async () => {
    const noChannels = botFiling({ available_channels: [], actor_credentials: [] });

    // Point 1: unconfirmed protocol never asserts "O tribunal retornou o protocolo", leaves receipt blank,
    // allows cancel, and renders court-check form requiring a written reason.
    await renderShow(
        {
            ...READY,
            status: 'handoff_required',
            handoff_requires_court_check: true,
            protocol_number: 'UNCONF-987',
            protocol_unconfirmed: true,
        },
        { bot_filing: noChannels },
    );
    assert.doesNotMatch(document.body.textContent, /O tribunal retornou o protocolo/i);
    assert.match(text('[data-filing="bot-handoff"]') ?? '', /inconclusiva.*UNCONF-987.*não confirmado/i);
    assert.match(text('[data-filing="handoff-protocol"]') ?? '', /inconclusiva.*UNCONF-987.*não confirmado/i);
    assert.equal($('[data-filing="receipt-form"] [name="protocol_number"]').value, '');
    assert.ok(Boolean(buttonByText('Cancelar pacote')));
    const form = $('[data-filing="court-check-form"]');
    assert.ok(Boolean(form));
    await act(() => form.querySelector('[name="confirmed_absent"]').click());
    await act(() => form.requestSubmit());
    assert.deepEqual(calls(), []);
    assert.match(form.textContent, /justificativa por escrito/i);
    await fill(form, { reason: 'Conferido nos autos do PJe: não há protocolo registrado.' });
    await act(() => form.requestSubmit());
    assert.deepEqual(calls(), [
        [
            'post',
            '/erp/juridico/peticionamento/5/confirmar-conferencia-tribunal',
            {
                revision: 4,
                confirmed_absent: true,
                reason: 'Conferido nos autos do PJe: não há protocolo registrado.',
            },
        ],
    ]);

    // Point 8: ConfirmationPanel displays target court and instance.
    assert.match(text('[data-filing="confirmation-target"]') ?? '', /e-SAJ \(8\.26\)/);
    assert.match(text('[data-filing="confirmation-target"]') ?? '', /1º grau/);

    // Point 7: submitting polls via router.reload and stops when status leaves submitting.
    let scheduledFn = null;
    let cleared = 0;
    const subMount = await renderShow({ ...READY, status: 'submitting' }, { bot_filing: noChannels });
    assert.match(document.body.textContent, /5 minutos/i);
    await subMount.unmount();
    activeMount = null;
    const origSet = window.setInterval;
    const origClear = window.clearInterval;
    window.setInterval = (fn) => {
        scheduledFn = fn;
        return 77;
    };
    window.clearInterval = () => {
        cleared += 1;
    };
    try {
        const mounted = await mount(
            h(ShowPage, {
                firm: FIRM,
                package: detail({ ...READY, status: 'submitting' }),
                court_profile: PROFILE,
                linked_deadline: null,
                attachments: [],
                available_documents: DOCS,
                attempts: [],
                attachment_roles: ROLES,
                can_manage: true,
                can_double_check: false,
                bot_filing: noChannels,
            }),
        );
        assert.ok(typeof scheduledFn === 'function');
        scheduledFn();
        assert.ok(calls().some((c) => c[0] === 'reload'));
        await act(() => mounted.unmount());
        assert.ok(cleared >= 1);
    } finally {
        window.setInterval = origSet;
        window.clearInterval = origClear;
    }
});

await test('nav: Certificados sits below Peticionamento behind law.cases.view', async () => {
    const source = await readFile(readRepoFile('resources/js/layouts/erp/nav.ts'), 'utf8');
    assert.match(
        source,
        /href: '\/erp\/juridico\/peticionamento',\s*permission: 'law\.cases\.view',?\s*\},\s*\{\s*label: credentialsText\.navLabel,\s*href: '\/erp\/juridico\/certificados',\s*permission: 'law\.cases\.view'/,
    );
    await renderCredentials();
    assert.equal(text('nav a[href="/erp/juridico/certificados"]'), 'Certificados (Peticionamento)');
});

const PALETTE =
    /\bslate-\d|\b(?:bg|text|border)-(?:white|black)\b|\b(?:gray|zinc|stone|red|amber|green|blue)-\d{2,3}\b/;

await test('static scan: vault sources use semantic tokens and never render secrets', async () => {
    const dir = 'resources/js/components/law/credentials';
    const files = (await readdir(readRepoFile(dir))).map((name) => `${dir}/${name}`);
    files.push(
        'resources/js/pages/Erp/Law/FilingCredentials/Index.tsx',
        'resources/js/components/law/filing/BotFilingPanel.tsx',
        'resources/js/i18n/filingCredentials.ts',
    );
    assert.ok(files.length >= 10);
    for (const file of files) {
        const source = await readFile(readRepoFile(file), 'utf8');
        assert.doesNotMatch(source, PALETTE, file);
        assert.doesNotMatch(source, /pfx_ciphertext|pin_ciphertext|wrapped_dek/, file);
    }
    await resetMount();
});
