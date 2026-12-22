// Wave 2 legal screens (#395): design-system confirmations and the Vault legal-hold dialog.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { act, installDom, mount } from './support/dom.mjs';
import { setPage } from './support/inertia-legal-stub.mjs';

installDom();
const React = await import('react');
const alias = { '@inertiajs/react': 'tests/support/inertia-legal-stub.mjs' };
const page = async (name) =>
    (await bundle(`resources/js/pages/Erp/Law/${name}.tsx`, `ui-legal-docs-${name.replace('/', '-')}`, alias)).default;

const Vault = await page('Vault');
const Templates = await page('DocumentTemplates');
const Memory = await page('Memory');
const Credentials = await page('Credentials/Index');
const Monitoring = await page('Monitoramento/Index');
const DomicilioShow = await page('Domicilio/Show');
const Packages = await page('FilingPackages/Index');

const FIRM = { id: 1, name: 'Escritório Teste' };
const DOCUMENT = {
    id: 7,
    title: 'Contrato social',
    kind: null,
    confidentiality_level: 'internal',
    lifecycle_state: 'arquivado',
    requires_review: false,
    current_version_number: 1,
    revision: 4,
    allowed_transitions: [],
    document_origin: 'nato_digital',
    size_bytes: null,
    sha256: null,
    created_at: null,
    legal_hold: false,
    can_delete: true,
    versions: [],
    lifecycle_logs: [],
};

async function render(Component, props) {
    installDom();
    setPage({ url: '/erp/juridico', props: { auth: { user: { id: 1, name: 'Ana', permissions: [] } }, ...props } });
    return mount(React.createElement(Component, props));
}

const vault = (document = {}) =>
    render(Vault, {
        firm: FIRM,
        documents: [{ ...DOCUMENT, ...document }],
        cases: [],
        contacts: [],
        kinds: ['other'],
        lifecycle_states: ['arquivado'],
        selected_lifecycle_state: 'arquivado',
        can_manage: true,
        can_manage_lifecycle: true,
        can_dispose: true,
    });

const calls = () => globalThis.__INERTIA_CALLS__;
const openDialog = () => document.querySelector('dialog[open]');
const button = (label, root = document) =>
    [...root.querySelectorAll('button')].find((b) => b.textContent.trim() === label);
const press = (label, root) => act(() => button(label, root).click());

async function typeReason(value) {
    const field = openDialog().querySelector('textarea[name="reason"]');
    await act(() => {
        Reflect.set(window.HTMLTextAreaElement.prototype, 'value', value, field);
        field.dispatchEvent(new window.Event('input', { bubbles: true }));
    });
}

const submitHold = () => act(() => openDialog().querySelector('form').requestSubmit());

await test('vault: one page heading', async () => {
    await vault();
    assert.equal(document.querySelectorAll('h1').length, 1);
});

await test('vault: a legal hold needs a reason and is sent only once', async () => {
    await vault();
    await press('Ativar bloqueio legal');
    assert.equal(Boolean(openDialog()), true);
    await typeReason('   ');
    await submitHold();
    assert.match(openDialog().textContent, /Informe o motivo do bloqueio legal\./);
    assert.equal(calls().length, 0);
    await typeReason('  Litígio em curso  ');
    await submitHold();
    await submitHold();
    assert.equal(calls().length, 1);
    const [method, url, data, options] = calls()[0];
    assert.deepEqual([method, url], ['post', '/erp/juridico/documentos/7/bloqueio-legal']);
    assert.deepEqual(data, { hold: true, expected_revision: 4, reason: 'Litígio em curso' });
    assert.equal(options.preserveState, 'errors');

    await act(() => options.onError({ reason: 'Motivo recusado.' }));
    await act(() => options.onFinish());
    assert.match(openDialog().textContent, /Motivo recusado\./);
    await submitHold();
    assert.equal(calls().length, 2, 'finished visits free the button');
    await act(() => calls()[1][3].onSuccess());
    assert.equal(Boolean(openDialog()), false);
});

await test('vault: releasing a hold posts directly', async () => {
    await vault({ legal_hold: true });
    await press('Remover bloqueio legal');
    const [, , data, options] = calls()[0];
    assert.deepEqual(data, { hold: false, expected_revision: 4 });
    assert.equal(options.preserveState, 'errors');
});

const TEMPLATE = {
    id: 3,
    name: 'Procuração',
    document_type: 'other',
    restricted: false,
    revision: 2,
    published_version_id: 9,
    source: '',
    versions: [],
    starter: false,
};
const MEMORY = {
    id: 5,
    title: 'Foro preferido',
    scope: 'firm',
    content: 'x',
    can_manage: true,
    created_at: '2026-12-01T12:00:00Z',
};
const CREDENTIAL = { id: 8, portal_name: 'e-SAJ', updated_at: '2026-12-01T12:00:00Z' };
const MONITOR = {
    id: 6,
    legal_case_id: 2,
    case_label: 'Caso A',
    active: true,
    revision: 3,
    new_count: 0,
    tribunal: 'TJSP',
};
const DOMICILIO = {
    firm: FIRM,
    client: { id: 4, legal_name: 'Acme', cnpj: '00', legal_nature: 'private', monitoring_enabled: false },
    checklist: { representation: {}, authorization: {}, dpa: {}, complete: false },
    representatives: [{ id: 12, user_id: 1, name: 'Bruno', cpf: '***', active: true }],
    credential: { present: true },
    members: [],
    communications: [],
    can_manage: true,
};

const CONFIRMATIONS = [
    {
        name: 'vault document',
        show: () => vault(),
        trigger: 'Remover',
        confirm: 'Remover',
        visit: ['delete', '/erp/juridico/documentos/7'],
    },
    {
        name: 'template unpublish',
        show: () =>
            render(Templates, {
                firm: FIRM,
                clauses: [],
                templates: [TEMPLATE],
                categories: [],
                document_types: ['other'],
                fields: [],
                can_manage: true,
                can_generate: false,
            }),
        trigger: 'Despublicar',
        confirm: 'Despublicar',
        visit: ['post', '/erp/juridico/modelos/3/despublicar'],
    },
    {
        name: 'memory entry',
        show: () => render(Memory, { firm: FIRM, memories: [MEMORY], proposals: [], can_manage: true }),
        trigger: 'Remover',
        confirm: 'Remover',
        visit: ['delete', '/erp/juridico/memoria/5'],
    },
    {
        name: 'court credential',
        show: () =>
            render(Credentials, { firm: FIRM, credentials: [CREDENTIAL], cases: [], members: [], can_manage: true }),
        trigger: 'Excluir',
        confirm: 'Excluir credencial',
        visit: ['delete', '/erp/juridico/cofre/8'],
    },
    {
        name: 'process monitor',
        show: () => render(Monitoring, { firm: FIRM, monitors: [MONITOR], candidates: [], configured: true }),
        trigger: 'Desligar',
        confirm: 'Desligar',
        visit: ['post', '/erp/juridico/monitoramento/6/desativar'],
    },
    {
        name: 'Domicílio credentials',
        show: () => render(DomicilioShow, DOMICILIO),
        trigger: 'Revogar credenciais',
        confirm: 'Revogar credenciais',
        visit: ['delete', '/erp/juridico/domicilio/4/credenciais'],
    },
    {
        name: 'Domicílio representative',
        show: () => render(DomicilioShow, DOMICILIO),
        trigger: 'Remover',
        confirm: 'Remover representante',
        visit: ['delete', '/erp/juridico/domicilio/4/representantes/12'],
    },
];

for (const { name, show, trigger, confirm, visit } of CONFIRMATIONS) {
    await test(`confirm: ${name} is sent only after the person confirms`, async () => {
        await show();
        window.confirm = () => assert.fail('the browser question is never used');
        await press(trigger);
        await press('Cancelar', openDialog());
        assert.equal(calls().length, 0);
        await press(trigger);
        await press(confirm, openDialog());
        assert.deepEqual(calls()[0].slice(0, 2), visit);
    });
}

await test('filing: the new package dialog follows the case filter', async () => {
    const props = { firm: FIRM, packages: [], cases: [{ id: 11, title: 'Caso A' }], petition_kinds: [], statuses: [] };
    const at = (caseId) =>
        React.createElement(Packages, { ...props, can_manage: true, filters: { status: null, case_id: caseId } });
    const view = await render(Packages, { ...props, can_manage: true, filters: { status: null, case_id: null } });
    await view.rerender(at(11));
    await press('Novo pacote de petição');
    assert.equal(openDialog().querySelector('select[name="case_id"]').value, '11');
});
