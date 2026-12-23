// The tax questions of the NFS-e settings, and what the preview asks for a national note (#459).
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
const Invoicing = (await bundle('resources/js/pages/Erp/Finance/Invoicing.tsx', 'ui-nfse-tax', alias)).default;

const LABELS = {
    ibscbs: 'IBS e CBS dos honorários',
    operation: 'Código da operação (cIndOp)',
    base: 'Base de cálculo de PIS e COFINS',
    federal: 'Tributos federais (%)',
    rate: 'Alíquota efetiva do Simples (%)',
    from2027: 'IBS e CBS a partir de 2027',
    fixedIss: 'Regime especial municipal (ISS)',
};
const ASKED = {
    national: ['ibscbs', 'operation', 'base', 'federal', 'fixedIss'],
    city: ['ibscbs', 'operation', 'fixedIss'],
    simples: ['rate', 'from2027'],
};

async function render(settings = {}, overrides = {}) {
    installDom();
    setPage({ url: '/erp', props: { auth: { user: { id: 1, name: 'Ana' }, permissions: ['finance.manage'] } } });
    globalThis.__INERTIA_ERRORS__ = undefined;
    const base = invoicingProps();
    const national = { enabled: true, municipality_ibge: '4106902', op_simp_nac: '1' };
    const nfse_settings = { ...base.nfse_settings, ...national, ...settings };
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
        const view = await render(settings);
        const shown = Object.keys(LABELS).filter((key) => field(view.container, LABELS[key]));
        assert.deepEqual(shown.sort(), [...ASKED[name]].sort(), name);
        await view.unmount();
    }
});

await test('the reduction shows its five requirements and is never confirmed in advance', async () => {
    const view = await render();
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
    const confirmed = await render({ ...codes, ibscbs_reduction_confirmed_at: '2026-12-20 10:00:00+00' });
    assert.match(confirmed.container.textContent, /Requisitos confirmados em 20\/12\/2026/);
    await confirmed.unmount();
    const older = await render({ ...codes, ibscbs_c_class_trib: '200028' });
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
    assert.match(dialog.textContent, /Empresas estatais.*não contam/);
    assert.equal(Boolean(field(dialog, 'O serviço é para uso')), false);
    const level = field(dialog, 'O cliente é um órgão público?');
    await change(level, '4');
    await submit(level.closest('form'));
    assert.equal(lastCall()[2].public_body_level, '4');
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
