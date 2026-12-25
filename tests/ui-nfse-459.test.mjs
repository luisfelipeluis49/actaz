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
    assert.doesNotMatch(open().textContent, /O pedido foi enviado/);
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

const SEEN = {
    status: 'incerta',
    rejection_code: 'NOTA_LOCALIZADA',
    nfse_number: '321',
    rejection_message: 'A prefeitura informou a nota nº 321, mas a consulta ainda não a confirmou.',
    rejection_guidance: 'Consulte o resultado de novo.',
};
const REGISTER = 'Registrar NFS-e';

await test('a note that was seen names its number, and an administrator can register it', async () => {
    const view = await page(SEEN);
    assert.match(view.container.textContent, /nota encontrada: nº 321/);
    assert.match(view.container.textContent, /informou a nota nº 321, mas o ActaZ não conseguiu confirmá-la/);
    assert.ok(button(QUERY, view.container));
    assert.ok(!button(CLOSE, view.container));
    assert.ok(!button(PREVIEW, view.container));
    await press('Cancelar fatura', view.container);
    assert.match(open().textContent, /registre a nota antes de cancelar a fatura/);
    await press('Voltar', open());
    await press(REGISTER, view.container);
    assert.equal(open().querySelector('input').value, '321');
    await view.unmount();

    const colleague = await page(SEEN, { is_admin: false });
    assert.ok(button(QUERY, colleague.container));
    assert.ok(!button(REGISTER, colleague.container));
    await colleague.unmount();

    const unknown = await page({ status: 'incerta' });
    assert.ok(!button(REGISTER, unknown.container));
    await unknown.unmount();

    const settings = { ...invoicingProps().nfse_settings, enabled: true };
    const sandbox = await page({ ...SEEN, environment: 'homologacao' }, { nfse_settings: settings });
    assert.ok(button(CLOSE, sandbox.container));
    await sandbox.unmount();
});

await test('a note registered by hand ends the attempt and no new one is offered', async () => {
    const view = await page({ status: 'encerrada_nota_manual', nfse_number: '321' });
    assert.match(view.container.textContent, /Encerrada: nota registrada na fatura/);
    assert.ok(!button(PREVIEW, view.container));
    assert.ok(!button(QUERY, view.container));
    await view.unmount();
});

await test('a refused resend keeps saying that the first result is unknown', async () => {
    const refused = { rejection_code: 'REENVIO_RECUSADO', rejection_message: 'Recusou o reenvio (1206): motivo.' };
    const pending = await page({ status: 'incerta', ...refused });
    assert.match(pending.container.textContent, /O resultado do primeiro envio continua desconhecido/);
    assert.ok(!button(CLOSE, pending.container));
    await press('Ver detalhes', pending.container);
    assert.match(open().textContent, /1206/);
    await pending.unmount();

    const missing = await page({ status: 'nao_localizada', not_found_confirmed: true, ...refused });
    assert.match(missing.container.textContent, /a consulta não encontrou a nota do primeiro envio/);
    assert.ok(button(CLOSE, missing.container));
    await missing.unmount();
});

await test('a cancelled invoice shows a note that came back, and nothing else', async () => {
    const invoices = [{ ...EMITTED_INVOICE, status: 'cancelada' }];
    const conflict = { status: 'incerta', rejection_code: 'CONFLITO_NOTA', nfse_number: '321' };
    const late = await page(conflict, { invoices });
    assert.match(late.container.textContent, /Esta fatura está cancelada, mas ainda há uma NFS-e em Produção/);
    assert.ok(button(QUERY, late.container));
    assert.ok(button('Resolver conflito', late.container));
    assert.ok(!button('Cancelar fatura', late.container));
    assert.ok(!button(PREVIEW, late.container));
    await late.unmount();

    const adopted = await page({ status: 'autorizada', nfse_number: '321' }, { invoices });
    assert.ok(button('Cancelar NFS-e na autoridade fiscal', adopted.container));
    await adopted.unmount();

    const ended = await page({ status: 'encerrada_sem_nota' }, { invoices });
    assert.doesNotMatch(ended.container.textContent, /ainda há uma NFS-e em Produção/);
    await ended.unmount();
});

await test('the conflict of a late note asks for a check of all notes and ends without a new one', async () => {
    const conflict = { status: 'incerta', rejection_code: 'CONFLITO_NOTA', nfse_number: '321', reopened_late: true };
    const view = await page(conflict);
    await press('Resolver conflito', view.container);
    assert.match(open().textContent, /confira no portal todas as notas desta fatura/);
    assert.doesNotMatch(open().textContent, /novo número|série de DPS/);
    await view.unmount();

    const closed = await page({ status: 'encerrada_conflito', nfse_number: '321', reopened_late: true });
    assert.match(closed.container.textContent, /não emite outra nota para esta fatura/);
    assert.ok(!button(PREVIEW, closed.container));
    assert.ok(button(REGISTER, closed.container));
    await press('Cancelar fatura', closed.container);
    assert.match(open().textContent, /apareceu depois do encerramento/);
    await closed.unmount();

    const foreign = await page({ status: 'encerrada_conflito', nfse_number: '321' });
    assert.ok(button(PREVIEW, foreign.container));
    await foreign.unmount();
});

await test('an open test note keeps its actions beside a production attempt that is closed', async () => {
    const test = { id: 8, invoice_id: 42, environment: 'homologacao', status: 'incerta', dps_id: 'DPS-2' };
    const nfse_test_documents = { 42: { ...test, rejection_code: 'CONFLITO_NOTA' } };
    const closed = await page({ status: 'encerrada_sem_nota' }, { nfse_test_documents });
    assert.match(closed.container.textContent, /não emite outra nota para esta fatura/);
    assert.ok(button('Resolver conflito', closed.container));
    await closed.unmount();

    const active = await page({ status: 'autorizada' }, { nfse_test_documents });
    assert.ok(!button('Resolver conflito', active.container));
    await active.unmount();
});

await test('a test reply that named a note stays visible beside a newer note', async () => {
    const test = { id: 8, invoice_id: 42, environment: 'homologacao', status: 'validada_teste', dps_id: 'DPS-2' };
    const named = { ...test, rejection_code: 'TESTE_COM_NOTA', rejection_message: 'cita a nota nº 321' };
    for (const environment of ['producao', 'homologacao']) {
        const newer = { id: 9, status: 'rejeitada', environment };
        const shown = await page(newer, { nfse_test_documents: { 42: named } });
        assert.ok(shown.container.querySelector('section[aria-label="Nota de teste (sem valor fiscal)"]'), environment);
        await shown.unmount();

        const plain = await page(newer, { nfse_test_documents: { 42: test } });
        assert.ok(
            !plain.container.querySelector('section[aria-label="Nota de teste (sem valor fiscal)"]'),
            environment,
        );
        await plain.unmount();
    }
});
