// What the NFS-e screens add for a firm that issues through the city of São Paulo (#439).
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { act, installDom, mount } from './support/dom.mjs';
import { setPage } from './support/inertia-stub.mjs';
import { EMITTED_INVOICE, invoicingProps } from './support/invoicing-props.mjs';
import { PREVIEW } from './support/nfse-preview.mjs';

installDom();
const React = await import('react');
const alias = { '@inertiajs/react': 'tests/support/inertia-stub.mjs' };
const Invoicing = (await bundle('resources/js/pages/Erp/Finance/Invoicing.tsx', 'ui-nfse-sao-paulo', alias)).default;

const CITY_SETTINGS = {
    enabled: true,
    cnpj: '11222333000181',
    municipality_ibge: '3550308',
    op_simp_nac: '1',
    iss_rate_bps: 200,
    own_pis_rate_bps: 65,
    own_cofins_rate_bps: 300,
};

async function render(settings = {}) {
    installDom();
    setPage({ url: '/erp', props: { auth: { user: { id: 1, name: 'Ana' }, permissions: ['finance.manage'] } } });
    globalThis.__INERTIA_ERRORS__ = undefined;
    globalThis.__INERTIA_FORM_ERRORS__ = undefined;
    const base = invoicingProps();
    const props = invoicingProps({
        invoices: [EMITTED_INVOICE],
        nfse_settings: { ...base.nfse_settings, ...CITY_SETTINGS, ...settings },
    });
    return mount(React.createElement(Invoicing, { firm: { name: 'Escritório' }, ...props }));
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
    const LABELS = ['Tributação do serviço', 'PIS do escritório (%)', 'COFINS do escritório (%)'];
    const city = await render();
    const form = field(city.container, LABELS[0]).closest('form');
    // No default: the firm has to choose.
    assert.equal(field(form, LABELS[0]).value, '');
    assert.equal(field(form, LABELS[1]).value, '0.65');
    assert.equal(field(form, LABELS[2]).value, '3.00');
    await change(field(form, LABELS[0]), 'T');
    await submit(form);
    const [method, url, sent] = globalThis.__INERTIA_CALLS__.at(-1);
    assert.deepEqual([method, url], ['patch', '/erp/financeiro/faturamento/nfse/configuracoes']);
    const { rps_taxation, own_pis_rate_percent, own_cofins_rate_percent } = sent;
    assert.deepEqual([rps_taxation, own_pis_rate_percent, own_cofins_rate_percent], ['T', '0.65', '3.00']);
    await city.unmount();

    // Only the city asks for its taxation. The rates of its own PIS and COFINS belong to every firm outside Simples
    // Nacional since the national note carries them too (#459).
    const others = [
        [{ op_simp_nac: '3' }, []],
        [{ municipality_ibge: '4106902' }, LABELS.slice(1)],
        [{ formerly_simples_migrated: true }, LABELS.slice(1)],
    ];
    for (const [settings, expected] of others) {
        const view = await render(settings);
        const shown = LABELS.filter((label) => field(view.container, label));
        assert.deepEqual(shown, expected, JSON.stringify(settings));
        await view.unmount();
    }
});

await test('the preview shows what the city receives and asks for missing client data', async () => {
    const realFetch = globalThis.fetch;
    const view = await render();
    const dialog = await openPreview(view, {
        taker_document_kind: 'cnpj',
        municipal_service_code: '03220',
        provider_lines: [{ label: 'PIS do escritório', value: 'R$ 6,50 (0,65%)' }],
        client_details: { address: null, personal_use: null, public_body_level: null },
        client_questions: { ...PREVIEW.client_questions, address: true, personal_use: true },
        blocking_issues: ['Informe o endereço do cliente.'],
        can_issue: false,
    });
    assert.match(dialog.textContent, /Código de serviço municipal/);
    assert.match(dialog.textContent, /PIS do escritórioR\$ 6,50 \(0,65%\)/);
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
