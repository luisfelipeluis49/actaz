// What the NFS-e screens add for a firm that issues through the city of São Paulo (#439).
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { act, installDom, mount } from './support/dom.mjs';
import { setPage } from './support/inertia-stub.mjs';
import { EMITTED_INVOICE, invoicingProps } from './support/invoicing-props.mjs';
import { PREVIEW } from './support/nfse-preview.mjs';
import { taxSettingsProps } from './support/tax-settings-props.mjs';

installDom();
const React = await import('react');
const alias = { '@inertiajs/react': 'tests/support/inertia-stub.mjs' };
const Invoicing = (await bundle('resources/js/pages/Erp/Finance/Invoicing.tsx', 'ui-nfse-sao-paulo', alias)).default;
const Settings = (await bundle('resources/js/pages/Erp/Adm/Impostos/Config.tsx', 'ui-nfse-sao-paulo-settings', alias))
    .default;

const CITY_SETTINGS = {
    enabled: true,
    cnpj: '11222333000181',
    municipality_ibge: '3550308',
    op_simp_nac: '1',
    iss_rate_bps: 200,
};

async function render(settings = {}, overrides = {}) {
    installDom();
    setPage({ url: '/erp', props: { auth: { user: { id: 1, name: 'Ana' }, permissions: ['finance.manage'] } } });
    globalThis.__INERTIA_ERRORS__ = undefined;
    globalThis.__INERTIA_FORM_ERRORS__ = undefined;
    const base = invoicingProps();
    const props = invoicingProps({
        invoices: [EMITTED_INVOICE],
        nfse_settings: { ...base.nfse_settings, ...CITY_SETTINGS, ...settings },
        ...overrides,
    });
    return mount(React.createElement(Invoicing, { firm: { name: 'Escritório' }, ...props }));
}

/** The page with the tax settings. */
async function renderSettings(settings = {}, nfse = {}) {
    await (await render()).unmount();
    const nfse_settings = { ...CITY_SETTINGS, ...settings };
    return mount(React.createElement(Settings, taxSettingsProps({ nfse_settings, nfse })));
}

async function openPreview(view, preview) {
    globalThis.fetch = async () => ({ ok: true, json: async () => ({ ...PREVIEW, ...preview }) });
    const button = [...view.container.querySelectorAll('button')].find(
        (element) => element.textContent.trim() === 'Prévia e emissão de NFS-e',
    );
    await act(() => button.click());
    return document.querySelector('dialog[open]');
}

const field = (root, label) =>
    [...root.querySelectorAll('label')]
        .find((element) => element.textContent.trim().startsWith(label))
        ?.parentElement.querySelector('input, select');

async function change(element, value) {
    await act(() => {
        Reflect.set(Object.getPrototypeOf(element), 'value', value, element);
        element.dispatchEvent(new window.Event('input', { bubbles: true }));
        element.dispatchEvent(new window.Event('change', { bubbles: true }));
    });
}

const submit = (form) => act(() => form.dispatchEvent(new window.Event('submit', { bubbles: true, cancelable: true })));

await test('each firm outside Simples sees only the tax fields its authority needs', async () => {
    const TAXATION = 'Tributação do serviço';
    const city = await renderSettings();
    const form = field(city.container, TAXATION).closest('form');
    // No default: the firm has to choose.
    assert.equal(field(form, TAXATION).value, '');
    // What the city service can and cannot do, with the start date of the server.
    for (const part of ['a partir de 01/03/2027', 'ISS fixo', 'mês anterior', 'nenhuma nota é criada']) {
        assert.ok(form.textContent.includes(part), part);
    }
    assert.doesNotMatch(form.textContent, /COFINS/);
    await change(field(form, TAXATION), 'T');
    await submit(form);
    const [method, url, sent] = globalThis.__INERTIA_CALLS__.at(-1);
    assert.deepEqual([method, url], ['patch', '/erp/financeiro/faturamento/nfse/configuracoes']);
    assert.equal(sent.rps_taxation, 'T');
    await city.unmount();

    // Only the city asks for its taxation.
    const others = [{ op_simp_nac: '3' }, { municipality_ibge: '4106902' }, { formerly_simples_migrated: true }];
    for (const settings of others) {
        const view = await renderSettings(settings);
        assert.equal(Boolean(field(view.container, TAXATION)), false, JSON.stringify(settings));
        assert.doesNotMatch(view.container.querySelector('#nfse').textContent, /Prefeitura de São Paulo/);
        await view.unmount();
    }
});

await test('the settings say that no real note can be issued while the server refuses it', async () => {
    const notice = 'A emissão em Produção ainda não está liberada';
    for (const production_notice of [notice, null]) {
        const view = await renderSettings({}, { production_notice });
        assert.equal(view.container.textContent.includes(notice), production_notice !== null);
        await view.unmount();
    }
});

await test('the preview shows what the city receives and asks for missing client data', async () => {
    const realFetch = globalThis.fetch;
    const view = await render();
    const dialog = await openPreview(view, {
        taker_document_kind: 'cnpj',
        municipal_service_code: '03220',
        provider_lines: [{ label: 'ISS pela conta do ActaZ', value: 'R$ 46,74 (5,00% sobre R$ 934,73)' }],
        client_details: { address: null, personal_use: null, public_body_level: null },
        client_questions: { ...PREVIEW.client_questions, address: true, personal_use: true },
        blocking_issues: ['Informe o endereço do cliente.'],
        can_issue: false,
    });
    assert.match(dialog.textContent, /Código de serviço municipal/);
    assert.match(dialog.textContent, /ISS pela conta do ActaZR\$ 46,74 \(5,00% sobre R\$ 934,73\)/);
    const values = {
        CEP: '01310-000',
        Logradouro: 'Rua Inventada',
        'Número (ou S/N)': '100',
        Bairro: 'Bela Vista',
        'Código IBGE do município': '3550308',
        UF: 'SP',
    };
    const form = field(dialog, 'CEP').closest('form');
    for (const [label, value] of Object.entries(values)) await change(field(form, label), value);
    await change(field(form, 'O serviço é para uso'), 'nao');
    await submit(form);
    const sent = globalThis.__INERTIA_CALLS__.at(-1);
    assert.deepEqual(sent.slice(0, 2), ['post', '/erp/financeiro/faturamento/42/nfse/tomador-dados']);
    assert.deepEqual(sent[2], {
        personal_use: 'nao',
        public_body_level: '',
        csll_agreement: '',
        address_street: 'Rua Inventada',
        address_number: '100',
        address_complement: '',
        address_district: 'Bela Vista',
        address_city_ibge: '3550308',
        address_state: 'SP',
        address_postal_code: '01310-000',
    });
    globalThis.fetch = realFetch;
    await view.unmount();
});

await test('the city divides the fee itself, so the preview promises only the total', async () => {
    const realFetch = globalThis.fetch;
    const view = await render();
    const dialog = await openPreview(view, {
        fee_split: {
            service_cents: '90756',
            cbs_cents: '9155',
            ibs_cents: '88',
            total_cents: '100000',
            shortfall_cents: '1',
            divided_by_authority: true,
        },
    });
    const text = dialog.querySelector('[data-nfse="split"]').textContent.replaceAll('\u00a0', ' ');
    for (const part of [
        'Conta do ActaZ',
        'Total da notaR$ 1.000,00',
        'A prefeitura calcula os impostos da nota',
        'somam R$ 0,01 a menos por arredondamento. A nota sai com o valor combinado',
    ]) {
        assert.ok(text.includes(part), `${part}: ${text}`);
    }
    assert.doesNotMatch(text, /Faltam/);
    globalThis.fetch = realFetch;
    await view.unmount();
});

await test('client data is asked for only when the issuer needs it', async () => {
    const realFetch = globalThis.fetch;
    const national = await render({ op_simp_nac: '3' });
    const plain = await openPreview(national, { taker_document_kind: 'cnpj' });
    assert.doesNotMatch(plain.textContent, /uso ou consumo pessoal/);
    await national.unmount();

    // A person (CPF) needs only the personal-use answer, and complete data stays folded.
    const city = await render();
    const dialog = await openPreview(city, {
        taker_document_kind: 'cpf',
        client_details: { address: null, personal_use: true, public_body_level: null },
        client_questions: { ...PREVIEW.client_questions, personal_use: true },
    });
    assert.ok(dialog.querySelector('details summary'));
    assert.equal(Boolean(field(dialog, 'CEP')), false);
    globalThis.fetch = realFetch;
    await city.unmount();
});
