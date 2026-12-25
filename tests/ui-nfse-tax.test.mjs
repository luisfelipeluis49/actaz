// The tax questions of the NFS-e settings, and what the preview asks for a national note (#459).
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
const Invoicing = (await bundle('resources/js/pages/Erp/Finance/Invoicing.tsx', 'ui-nfse-tax', alias)).default;
const Settings = (await bundle('resources/js/pages/Erp/Adm/Impostos/Config.tsx', 'ui-nfse-tax-settings', alias))
    .default;

const LABELS = {
    ibscbs: 'IBS e CBS dos honorários',
    operation: 'Código da operação (cIndOp)',
    taxation: 'Tributação do serviço',
    federal: 'Tributos federais (%)',
    from2027: 'IBS e CBS a partir de 2027',
    fixedIss: 'Regime especial municipal (ISS)',
};
const ASKED = {
    national: ['ibscbs', 'operation', 'federal', 'fixedIss'],
    city: ['ibscbs', 'operation', 'taxation', 'fixedIss'],
    simples: ['from2027'],
};

const NATIONAL = { enabled: true, municipality_ibge: '4106902', op_simp_nac: '1' };

function start(shared) {
    installDom();
    const auth = { user: { id: 1, name: 'Ana' }, permissions: ['finance.manage'] };
    setPage({ url: '/erp', props: { auth, ...shared } });
    globalThis.__INERTIA_ERRORS__ = undefined;
}

/** The page with the tax settings. */
async function renderSettings(settings = {}) {
    start({});
    return mount(React.createElement(Settings, taxSettingsProps({ nfse_settings: { ...NATIONAL, ...settings } })));
}

async function render(settings = {}, overrides = {}) {
    start({ fee_tax_notice: overrides.fee_tax_notice });
    const nfse_settings = { ...invoicingProps().nfse_settings, ...NATIONAL, ...settings };
    const props = invoicingProps({ invoices: [EMITTED_INVOICE], nfse_settings, ...overrides });
    return mount(React.createElement(Invoicing, { firm: { name: 'Escritório' }, ...props }));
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
const lastCall = () => globalThis.__INERTIA_CALLS__.at(-1);

await test('each regime sees only its own tax questions', async () => {
    const firms = { national: {}, city: { municipality_ibge: '3550308' }, simples: { op_simp_nac: '3' } };
    for (const [name, settings] of Object.entries(firms)) {
        const view = await renderSettings(settings);
        const shown = Object.keys(LABELS).filter((key) => field(view.container, LABELS[key]));
        assert.deepEqual(shown, ASKED[name], name);
        await view.unmount();
    }
});

await test('the reduction shows its five requirements and is never confirmed in advance', async () => {
    const view = await renderSettings();
    const choice = field(view.container, LABELS.ibscbs);
    assert.equal(choice.value, '');
    await change(choice, 'reduced');
    assert.equal(field(view.container, LABELS.operation).value, '100301');
    const box = [...view.container.querySelectorAll('label')]
        .find((label) => label.textContent.includes('cumpre os cinco requisitos'))
        .querySelector('input');
    assert.equal(box.checked, false);
    assert.equal(box.closest('div').querySelectorAll('li').length, 5);
    await act(() => box.click());
    await submit(choice.closest('form'));
    const sent = lastCall()[2];
    assert.deepEqual(
        [sent.ibscbs_cst, sent.ibscbs_c_class_trib, sent.ibscbs_c_ind_op, sent.confirm_ibscbs_reduction],
        ['200', '200052', '100301', true],
    );
    // Another choice takes the confirmation back.
    await change(choice, 'full');
    await change(choice, 'reduced');
    await submit(choice.closest('form'));
    assert.equal(lastCall()[2].confirm_ibscbs_reduction, false);
    await view.unmount();
});

await test('a stored confirmation and older codes are shown as they are', async () => {
    const codes = { ibscbs_c_ind_op: '100301', ibscbs_cst: '200', ibscbs_c_class_trib: '200052' };
    const confirmed = await renderSettings({ ...codes, ibscbs_reduction_confirmed_at: '2026-12-20 10:00:00+00' });
    assert.match(confirmed.container.textContent, /Requisitos confirmados em 20\/12\/2026/);
    await confirmed.unmount();
    const older = await renderSettings({ ...codes, ibscbs_c_class_trib: '200028' });
    const choice = field(older.container, LABELS.ibscbs);
    assert.equal(choice.value, 'kept');
    assert.match(choice.textContent, /Códigos atuais \(CST 200 \/ 200028\)/);
    await older.unmount();
});

async function openPreview(view, preview) {
    globalThis.fetch = async () => ({ ok: true, json: async () => ({ ...PREVIEW, ...preview }) });
    const button = [...view.container.querySelectorAll('button')].find(
        (element) => element.textContent.trim() === 'Prévia e emissão de NFS-e',
    );
    await act(() => button.click());
    return document.querySelector('dialog[open]');
}

await test('a public body is asked for its government and the note for the kind of purchase', async () => {
    const realFetch = globalThis.fetch;
    const view = await render();
    const questions = { address: false, personal_use: false, public_body: true, purchase: false };
    const unknown = { address: null, personal_use: null, public_body_level: null };
    const dialog = await openPreview(view, { client_details: unknown, client_questions: questions });
    assert.match(dialog.textContent, /ou estatal de estado ou município/);
    assert.equal(Boolean(field(dialog, 'O serviço é para uso')), false);
    const level = field(dialog, 'Quem paga');
    await change(level, '4');
    await change(field(dialog, 'Tem convênio com a União'), 'nao');
    await submit(level.closest('form'));
    assert.equal(lastCall()[2].public_body_level, '4');
    assert.equal(lastCall()[2].csll_agreement, 'nao');
    await view.unmount();

    const known = await render();
    const purchase = await openPreview(known, {
        client_details: { ...unknown, public_body_level: '4' },
        client_questions: { ...questions, purchase: true },
    });
    const kind = field(purchase, 'Como o pagamento e o serviço se relacionam?');
    assert.equal(kind.value, '1');
    assert.equal(Boolean(field(purchase, 'Chave de acesso da nota anterior')), false);
    await change(kind, '2');
    await change(field(purchase, 'Chave de acesso da nota anterior'), 'CHAVE');
    const confirm = [...purchase.querySelectorAll('button')].find((b) => b.textContent.includes('Confirmar e emitir'));
    await act(() => confirm.click());
    assert.deepEqual(lastCall(), ['post', '/erp/financeiro/faturamento/42/nfse/emissao']);
    const { purchase_kind, purchase_reference } = globalThis.__INERTIA_DATA__;
    assert.deepEqual([purchase_kind, purchase_reference], ['2', 'CHAVE']);
    globalThis.fetch = realFetch;
    await known.unmount();
});

const spaces = (text) => text.replaceAll('\u00a0', ' ');

await test('the preview always shows how the fee is split, and a cent that cannot be reached', async () => {
    const realFetch = globalThis.fetch;
    const split = {
        service_cents: '93473',
        cbs_cents: '6465',
        ibs_cents: '62',
        total_cents: '100000',
        shortfall_cents: '0',
        divided_by_authority: false,
    };
    const view = await render();
    const dialog = await openPreview(view, { fee_split: split });
    const section = dialog.querySelector('[data-nfse="split"]');
    const text = spaces(section.textContent);
    for (const part of ['R$ 934,73', 'R$ 64,65', 'R$ 0,62', 'R$ 1.000,00', 'já estão dentro do valor combinado']) {
        assert.ok(text.includes(part), `${part}: ${text}`);
    }
    assert.equal(text.includes('Faltam'), false);
    await view.unmount();

    const short = await render();
    const missing = await openPreview(short, {
        fee_split: { ...split, total_cents: '99999', shortfall_cents: '1' },
    });
    assert.match(spaces(missing.textContent), /Faltam R\$ 0,01 para o valor combinado/);
    await short.unmount();

    // Refused notes have no split.
    const none = await render();
    const plain = await openPreview(none, {});
    assert.equal(Boolean(plain.querySelector('[data-nfse="split"]')), false);
    globalThis.fetch = realFetch;
    await none.unmount();
});

await test('a note whose total is not the announced one says so and stays issued', async () => {
    const sent = { id: 7, invoice_id: EMITTED_INVOICE.id, environment: 'producao', dps_id: 'DPS-1', is_stale: false };
    const note = { ...sent, status: 'autorizada', nfse_number: '77', differing_total_cents: '100288' };
    const view = await render({}, { nfse_documents: { [EMITTED_INVOICE.id]: note } });
    const text = spaces(view.container.textContent);
    assert.match(text, /O total desta nota é R\$ 1\.002,88, diferente do que a prévia mostrou/);
    await view.unmount();
    const equal = await render(
        {},
        { nfse_documents: { [EMITTED_INVOICE.id]: { ...note, differing_total_cents: null } } },
    );
    assert.equal(equal.container.textContent.includes('O total desta nota'), false);
    await equal.unmount();
});
