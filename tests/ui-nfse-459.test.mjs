// Ways out of an unfinished NFS-e attempt on the invoicing page (#459): discard, close, look up again.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { act, installDom, mount } from './support/dom.mjs';
import { setPage } from './support/inertia-stub.mjs';
import { EMITTED_INVOICE, invoicingProps } from './support/invoicing-props.mjs';

installDom();
const React = await import('react');
const alias = { '@inertiajs/react': 'tests/support/inertia-stub.mjs' };
const Invoicing = (await bundle('resources/js/pages/Erp/Finance/Invoicing.tsx', 'ui-nfse-459', alias)).default;

const QUERY = 'Consultar resultado na autoridade fiscal';
const PREVIEW = 'Prévia e emissão de NFS-e';
const CLOSE = 'Encerrar tentativa';
const DISCARD = 'Descartar tentativa';
const BASE = '/erp/financeiro/faturamento/42';

const calls = () => globalThis.__INERTIA_CALLS__;
const open = () => document.querySelector('dialog[open]');
const button = (text, root = document) =>
    [...root.querySelectorAll('button')].find((element) => element.textContent.trim() === text);
const press = (text, root) => act(() => button(text, root).click());
const submit = () =>
    act(() => {
        const event = new window.Event('submit', { bubbles: true, cancelable: true });
        open().querySelector('form').dispatchEvent(event);
    });

async function type(element, value) {
    await act(() => {
        Reflect.set(Object.getPrototypeOf(element), 'value', value, element);
        element.dispatchEvent(new window.Event('input', { bubbles: true }));
    });
}

/** The invoicing page with one note on its invoice, seen by a firm administrator unless told otherwise. */
async function page(fields, extra = {}) {
    installDom();
    setPage({ url: '/erp', props: { auth: { user: { id: 1, name: 'Ana' }, permissions: ['finance.manage'] } } });
    globalThis.__INERTIA_ERRORS__ = undefined;
    globalThis.__INERTIA_FORM_ERRORS__ = undefined;
    const settings = { ...invoicingProps().nfse_settings, enabled: true, environment: 'producao' };
    const doc = { id: 7, invoice_id: 42, environment: 'producao', dps_id: 'DPS-1', is_stale: false, ...fields };
    const props = invoicingProps({
        invoices: [EMITTED_INVOICE],
        nfse_settings: settings,
        nfse_documents: { 42: doc },
        nfse_test_documents: {},
        ...extra,
    });
    return mount(React.createElement(Invoicing, { firm: { name: 'Escritório' }, ...props }));
}

const NOT_FOUND = {
    status: 'nao_localizada',
    rejection_code: 'NAO_LOCALIZADA',
    rejection_message: 'A prefeitura não localizou nota para este RPS.',
};

await test('a stale attempt that was never sent can be discarded by whoever may issue', async () => {
    const view = await page({ status: 'preparada', is_stale: true }, { is_admin: false });
    await press(DISCARD, view.container);
    assert.match(open().textContent, /Nada desta tentativa foi enviado/);
    await submit();
    assert.deepEqual(calls(), [['post', `${BASE}/nfse/descarte`, { document_id: 7 }]]);
    await view.unmount();

    const live = await page({ status: 'preparada' });
    assert.equal(button(DISCARD, live.container), undefined);
    await live.unmount();
});

await test('closing a note that was not found warns first and needs the check and the reason', async () => {
    const view = await page({ ...NOT_FOUND, not_found_confirmed: true });
    assert.ok(button(QUERY, view.container));
    await press(CLOSE, view.container);
    assert.match(open().textContent, /Pode existir uma nota válida na prefeitura/);
    assert.match(open().textContent, /procure pelo cliente, pelo valor e pelo mês/);
    assert.match(open().textContent, /DPS-1/);
    assert.match(open().textContent, /o ActaZ não emite outra nota para esta fatura/);
    assert.equal(button(CLOSE, open()).disabled, true);
    await submit();
    assert.deepEqual(calls(), []);

    await type(open().querySelector('input[maxlength="255"]'), 'Conferido no portal da prefeitura.');
    await act(() => open().querySelector('input[type="checkbox"]').click());
    await submit();
    const sent = { document_id: 7, reason_text: 'Conferido no portal da prefeitura.', confirm_no_note: true };
    assert.deepEqual(calls(), [['post', `${BASE}/nfse/encerramento`, sent]]);
    await view.unmount();
});

await test('closing waits for a clear lookup and is offered to administrators only', async () => {
    const early = await page(NOT_FOUND);
    assert.equal(button(CLOSE, early.container), undefined);
    await press(QUERY, early.container);
    assert.deepEqual(globalThis.__INERTIA_DATA__, { document_id: 7 });
    await press('Ver detalhes', early.container);
    assert.match(open().textContent, /consulte o resultado de novo pelo menos 2 minutos depois/);
    await early.unmount();

    const colleague = await page({ ...NOT_FOUND, not_found_confirmed: true }, { is_admin: false });
    assert.ok(button(QUERY, colleague.container));
    assert.equal(button(CLOSE, colleague.container), undefined);
    await colleague.unmount();
});

await test('an attempt of which nothing was sent says so and is closed with a reason only', async () => {
    const view = await page({ status: 'incerta', nothing_sent: true, rejection_message: 'Resposta desconhecida.' });
    assert.match(view.container.textContent, /Nada foi enviado: a consulta feita antes do envio/);
    await press(CLOSE, view.container);
    assert.doesNotMatch(open().textContent, /Pode existir uma nota/);
    assert.equal(open().querySelector('input[type="checkbox"]'), null);
    await type(open().querySelector('input[maxlength="255"]'), 'Emissão feita em outro dia.');
    await submit();
    const sent = { document_id: 7, reason_text: 'Emissão feita em outro dia.', confirm_no_note: false };
    assert.deepEqual(calls(), [['post', `${BASE}/nfse/encerramento`, sent]]);
    await view.unmount();

    const unknown = await page({ status: 'incerta' });
    assert.equal(button(CLOSE, unknown.container), undefined);
    assert.match(unknown.container.textContent, /O reenvio está bloqueado/);
    await unknown.unmount();
});

await test('after a closed or a replaced note no new one is offered, and cancelling the invoice warns', async () => {
    const closed = await page({ status: 'encerrada_sem_nota' });
    assert.match(closed.container.textContent, /não emite outra nota para esta fatura/);
    assert.equal(button(PREVIEW, closed.container), undefined);
    assert.ok(button('Registrar NFS-e', closed.container));
    await press('Cancelar fatura', closed.container);
    assert.match(open().textContent, /confira no portal que não existe nota válida/);
    await closed.unmount();

    const message = 'Chave de acesso da nota substituta: 123.';
    const replaced = await page({ status: 'cancelada', replaced: true, rejection_message: message });
    assert.equal(button(PREVIEW, replaced.container), undefined);
    await press('Ver detalhes', replaced.container);
    assert.match(open().textContent, /nota substituta: 123/);
    await press('Fechar', open());
    await press('Cancelar fatura', replaced.container);
    assert.match(open().textContent, /Registre a nota substituta antes/);
    await replaced.unmount();

    for (const status of ['descartada', 'cancelada']) {
        const free = await page({ status });
        assert.ok(button(PREVIEW, free.container), status);
        await free.unmount();
    }
});

await test('a pending cancellation shows the reason that is stored, also in the first minutes', async () => {
    const stored = { rejection_message: 'Recusado: prazo encerrado.', rejection_guidance: 'Consulte o resultado.' };
    for (const is_stale of [true, false]) {
        const view = await page({ status: 'cancelando', is_stale, ...stored });
        assert.equal(Boolean(button(QUERY, view.container)), is_stale);
        assert.doesNotMatch(view.container.textContent, /em andamento/);
        await press('Ver detalhes', view.container);
        assert.match(open().textContent, /Recusado: prazo encerrado\./);
        await view.unmount();
    }
});

await test('a test mode that keeps nothing never says that a note was not found', async () => {
    const settings = { ...invoicingProps().nfse_settings, enabled: true };
    const doc = { status: 'nao_localizada', environment: 'homologacao', rejection_code: 'TESTE_SEM_REGISTRO' };
    const view = await page(doc, { nfse_settings: settings });
    assert.match(view.container.textContent, /Teste sem registro/);
    assert.match(view.container.textContent, /não guarda nada, então não há nota para consultar/);
    assert.doesNotMatch(view.container.textContent, /não encontrou|Não localizada/);
    assert.equal(button(QUERY, view.container), undefined);
    await press(CLOSE, view.container);
    assert.match(open().textContent, /tentativa de teste, sem valor fiscal/);
    await view.unmount();
});
