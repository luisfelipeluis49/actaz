// The NFS-e screens of the invoicing page (#439): preview, conflict, test notes and the dialogs.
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
const Invoicing = (await bundle('resources/js/pages/Erp/Finance/Invoicing.tsx', 'ui-nfse-439', alias)).default;

async function render(props) {
    installDom();
    const auth = { user: { id: 1, name: 'Ana' }, permissions: ['finance.manage'] };
    setPage({ url: '/erp', props: { auth, closed_months: props.closed_months } });
    globalThis.__INERTIA_ERRORS__ = undefined;
    globalThis.__INERTIA_FORM_ERRORS__ = undefined;
    return mount(React.createElement(Invoicing, { firm: { name: 'Escritório' }, ...props }));
}

const calls = () => globalThis.__INERTIA_CALLS__;
const button = (text, root = document) =>
    [...root.querySelectorAll('button')].find((element) => element.textContent.trim() === text);
const open = () => document.querySelector('dialog[open]');
const press = (text, root) => act(() => button(text, root).click());
const submit = () =>
    act(() => {
        open()
            .querySelector('form')
            .dispatchEvent(new window.Event('submit', { bubbles: true, cancelable: true }));
    });

async function change(element, value) {
    await act(() => {
        Reflect.set(Object.getPrototypeOf(element), 'value', value, element);
        element.dispatchEvent(new window.Event('input', { bubbles: true }));
        element.dispatchEvent(new window.Event('change', { bubbles: true }));
    });
}

const note = (fields) => ({
    id: 1,
    invoice_id: 42,
    environment: 'homologacao',
    is_stale: false,
    invoice_out_of_sync: false,
    ...fields,
});

function nfsePage(document, extra = {}) {
    const base = invoicingProps();
    return invoicingProps({
        invoices: [EMITTED_INVOICE],
        nfse_settings: { ...base.nfse_settings, enabled: true },
        nfse_documents: document ? { 42: note(document) } : {},
        nfse_test_documents: {},
        ...extra,
    });
}

const CONFLICT = {
    status: 'incerta',
    environment: 'producao',
    rejection_code: 'CONFLITO_NOTA',
    rejection_message: 'O tomador da nota encontrada é outro.',
    nfse_number: '77',
    access_key: '3'.repeat(50),
};
const QUERY = 'Consultar resultado na autoridade fiscal';
const PREVIEW_BUTTON = 'Prévia e emissão de NFS-e';

await test('cancelling the note of a closed month says first that the invoice stays', async () => {
    const issued = { status: 'autorizada', environment: 'producao', has_authorized_xml: true };
    // Its fee is of November and it was issued in December: each of the two months stops the cancellation.
    const invoices = [{ ...EMITTED_INVOICE, competence_month: '2026-11-01', issued_on: '2026-12-22' }];
    for (const [closed, warns] of [
        [['2026-11-01'], true],
        [['2026-12-01'], true],
        [['2026-10-01'], false],
    ]) {
        const props = nfsePage(issued, { invoices, closed_months: closed });
        const view = await render(props);
        await press('Cancelar NFS-e na autoridade fiscal', view.container);
        assert.equal(
            /a fatura só pode ser cancelada depois que um administrador reabrir/.test(open().textContent),
            warns,
        );
        await view.unmount();
    }
});

await test('invoicing page shows NFS-e preview button only when NFS-e is enabled', async () => {
    const offView = await render(invoicingProps({ invoices: [EMITTED_INVOICE] }));
    assert.equal(button(PREVIEW_BUTTON, offView.container), undefined);
    assert.match(offView.container.textContent, /Desativada/);
    await offView.unmount();

    const onView = await render(nfsePage());
    assert.ok(button(PREVIEW_BUTTON, onView.container));
    assert.match(onView.container.textContent, /Ativa · Homologação/);
    await onView.unmount();
});

await test('an abandoned NFS-e attempt has a way forward and a live one can be reloaded', async () => {
    const realFetch = globalThis.fetch;
    for (const status of ['preparada', 'enviando']) {
        const view = await render(nfsePage({ status }));
        assert.match(view.container.textContent, /Envio em andamento\./);
        assert.equal(button(PREVIEW_BUTTON, view.container), undefined);
        await press('Atualizar', view.container);
        assert.deepEqual(calls(), [['reload']]);
        await view.unmount();
    }

    const prepared = await render(nfsePage({ status: 'preparada', is_stale: true }));
    assert.match(prepared.container.textContent, /nada foi transmitido\. Abra a prévia para continuar/);
    globalThis.fetch = async () => ({ ok: true, json: async () => ({ ...PREVIEW, is_same_id_resend: true }) });
    await press(PREVIEW_BUTTON, prepared.container);
    assert.match(open().textContent, /nada foi transmitido, e será usado o mesmo/);
    assert.ok(button('Confirmar e emitir NFS-e', open()));
    await prepared.unmount();

    // A validation creates no note, but an answer that names one is never shown as "no note".
    const tested = { status: 'validada_teste', environment: 'homologacao' };
    const plain = await render(nfsePage(tested));
    assert.match(plain.container.textContent, /Nenhuma nota foi emitida/);
    await plain.unmount();
    const named = await render(nfsePage({ ...tested, rejection_code: 'TESTE_COM_NOTA' }));
    assert.match(named.container.textContent, /A resposta do teste cita uma nota/);
    assert.doesNotMatch(named.container.textContent, /Nenhuma nota foi emitida/);
    await named.unmount();

    const sending = await render(nfsePage({ status: 'enviando', is_stale: true }));
    assert.match(sending.container.textContent, /Resultado desconhecido/);
    await press(QUERY, sending.container);
    assert.deepEqual(calls(), [['post', '/erp/financeiro/faturamento/42/nfse/consulta']]);
    assert.deepEqual(globalThis.__INERTIA_DATA__, { document_id: 1 });
    await sending.unmount();
    globalThis.fetch = realFetch;
});

await test('NFS-e preview opens in a dialog that stays put while sending and after a refusal', async () => {
    let loads = 0;
    const realFetch = globalThis.fetch;
    globalThis.fetch = async () => {
        loads += 1;
        return { ok: true, json: async () => PREVIEW };
    };
    const view = await render(nfsePage());
    await press(PREVIEW_BUTTON, view.container);
    const dialog = open();
    assert.match(dialog.textContent, /R\$\s985,00/);
    assert.match(dialog.textContent, /99\.999\.999\/0001-91/);

    const confirm = dialog.querySelector('footer button:last-child');
    await act(() => confirm.click());
    await act(() => confirm.click());
    assert.deepEqual(calls(), [['post', '/erp/financeiro/faturamento/42/nfse/emissao']]);
    await act(() => dialog.querySelector('[aria-label="Fechar"]').click());
    await act(() => dialog.click());
    await act(() => dialog.dispatchEvent(new window.Event('cancel', { cancelable: true })));
    const escape = new window.KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true });
    document.body.dispatchEvent(escape);
    assert.equal(escape.defaultPrevented, true);
    assert.ok(open());

    const options = globalThis.__INERTIA_POST_OPTIONS__;
    await act(() => {
        options.onError({ preview: 'As configurações mudaram.' });
        options.onFinish();
    });
    assert.match(dialog.textContent, /As configurações mudaram\./);
    assert.equal(loads, 2);
    await press('Fechar prévia', open());
    assert.equal(open(), null);
    globalThis.fetch = realFetch;
    await view.unmount();
});

await test('a conflict is explained to everybody and resolved only by an administrator', async () => {
    const viewer = await render(nfsePage(CONFLICT, { is_admin: false, can_manage: false }));
    assert.match(viewer.container.textContent, /Um administrador precisa conferir e resolver/);
    assert.match(viewer.container.textContent, /nota encontrada: nº 77/);
    assert.doesNotMatch(viewer.container.textContent, /CONFLITO_NOTA/);
    for (const label of ['Resolver conflito', 'Cancelar fatura', 'Registrar NFS-e']) {
        assert.equal(button(label, viewer.container), undefined);
    }
    await viewer.unmount();

    const admin = await render(nfsePage(CONFLICT));
    /* The stored XML may be unreadable, and only a lookup can fetch it again (#459). */
    assert.ok(button(QUERY, admin.container));
    await press('Resolver conflito', admin.container);
    assert.match(open().textContent, /nova nota receberá um novo número/);
    assert.match(open().textContent, /série de DPS\/RPS que nenhum outro sistema utilize/);
    await change(open().querySelector('input[maxlength="255"]'), 'Nota de outro sistema, conferida.');
    assert.match(open().textContent, /Nota encontrada nº77/);
    assert.match(open().textContent, new RegExp('3'.repeat(50)));
    const check = open().querySelector('input[type="checkbox"]');
    assert.equal(check.checked, false);
    assert.equal(button('Encerrar tentativa', open()).disabled, true);
    assert.match(open().textContent, /marque a conferência acima/);
    await submit();
    assert.deepEqual(calls(), []);
    await act(() => check.click());
    assert.equal(button('Encerrar tentativa', open()).disabled, false);
    await submit();
    const sent = { reason_text: 'Nota de outro sistema, conferida.', confirm_not_ours: true };
    assert.deepEqual(calls(), [['post', '/erp/financeiro/faturamento/42/nfse/conflito', sent]]);
    await admin.unmount();
});

await test('an invoice left behind is updated, and a closed conflict says what comes next', async () => {
    const behind = await render(nfsePage({ status: 'autorizada', environment: 'producao', invoice_out_of_sync: true }));
    await press('Atualizar fatura', behind.container);
    assert.deepEqual(calls(), [['post', '/erp/financeiro/faturamento/42/nfse/consulta']]);
    assert.deepEqual(globalThis.__INERTIA_DATA__, { document_id: 1 });
    await behind.unmount();

    const closed = await render(nfsePage({ status: 'encerrada_conflito' }));
    assert.match(closed.container.textContent, /série exclusiva de DPS\/RPS/);
    assert.ok(button(PREVIEW_BUTTON, closed.container));
    await closed.unmount();
});

await test('an open test note beside a production one is marked and can neither cancel nor download', async () => {
    const beside = { nfse_test_documents: { 42: note({ id: 2, status: 'incerta' }) } };
    const production = { status: 'autorizada', environment: 'producao', has_authorized_xml: true };
    const view = await render(nfsePage(production, beside));
    const testNote = view.container.querySelector('section[aria-label="Nota de teste (sem valor fiscal)"]');
    assert.match(testNote.textContent, /SEM VALOR FISCAL/);
    assert.ok(button(QUERY, testNote));
    assert.equal(testNote.querySelector('a'), null);
    assert.equal(button('Cancelar NFS-e na autoridade fiscal', testNote), undefined);
    await view.unmount();

    const uncertain = await render(nfsePage({ status: 'incerta', environment: 'producao' }, beside));
    const section = uncertain.container.querySelector('section[aria-label^="Nota de teste"]');
    await press(QUERY, section);
    assert.deepEqual(globalThis.__INERTIA_DATA__, { document_id: 2 });
    await uncertain.unmount();
});

await test('a test note beside a production one is offered a lookup, never a retry or a conflict', async () => {
    const production = { status: 'autorizada', environment: 'producao' };
    const states = [
        [{ status: 'enviando', is_stale: true }, true],
        [{ status: 'cancelando', is_stale: true }, true],
        [{ status: 'incerta', rejection_code: 'CONFLITO_NOTA' }, true],
        [{ status: 'nao_localizada' }, true],
        [{ status: 'nao_localizada', rejection_code: 'TESTE_SEM_REGISTRO' }, false],
    ];
    for (const [fields, lookup] of states) {
        const beside = { nfse_test_documents: { 42: note({ id: 2, ...fields }) } };
        const view = await render(nfsePage(production, beside));
        const section = view.container.querySelector('section[aria-label^="Nota de teste"]');
        assert.equal(Boolean(button(QUERY, section)), lookup, fields.status);
        for (const label of ['Tentar cancelar novamente', 'Resolver conflito']) {
            assert.equal(button(label, section), undefined);
        }
        await view.unmount();
    }
});

await test('a note with no readable issue date offers its XML, the reason and the date, not the update', async () => {
    const view = await render(
        nfsePage({
            status: 'autorizada',
            environment: 'producao',
            invoice_out_of_sync: true,
            has_authorized_xml: true,
            rejection_code: 'DATA_EMISSAO_AUSENTE',
            rejection_message: 'Data de emissão ausente no XML.',
            rejection_guidance: 'Baixe o XML e confira a data no portal.',
        }),
    );
    assert.equal(button('Atualizar fatura', view.container), undefined);
    assert.ok(view.container.querySelector('a[href="/erp/financeiro/faturamento/42/nfse/xml"]'));
    await press('Ver detalhes', view.container);
    assert.match(open().textContent, /Data de emissão ausente no XML\./);
    assert.match(open().textContent, /confira a data no portal/);
    await press('Fechar', open());

    await press('Informar data de emissão', view.container);
    await change(open().querySelector('input[type="date"]'), '2026-12-22');
    await submit();
    const sent = { document_id: 1, issued_on: '2026-12-22' };
    assert.deepEqual(calls(), [['post', '/erp/financeiro/faturamento/42/nfse/data-emissao', sent]]);
    await view.unmount();
});

await test('manual registration and invoice cancellation open in dialogs with the same requests', async () => {
    const view = await render(nfsePage());
    assert.equal(view.container.querySelector('input[maxlength="160"]'), null);
    await press('Registrar NFS-e', view.container);
    await change(open().querySelector('form input'), 'MANUAL-1');
    await change(open().querySelector('input[type="date"]'), '2026-12-23');
    await submit();
    const nsfe = { nsfe_number: 'MANUAL-1', nsfe_issued_on: '2026-12-23', nsfe_xml: null };
    assert.deepEqual(calls(), [['patch', '/erp/financeiro/faturamento/42/nsfe', nsfe]]);
    assert.equal(open(), null);

    await press('Cancelar fatura', view.container);
    await change(open().querySelector('input[maxlength="160"]'), 'Cobrança em duplicidade');
    globalThis.__INERTIA_ERRORS__ = {};
    await submit();
    const reason = { reason: 'Cobrança em duplicidade' };
    assert.deepEqual(calls()[1], ['post', '/erp/financeiro/faturamento/42/cancelamentos', reason]);
    for (const failure of ['onNetworkError', 'onHttpException']) {
        await act(() => assert.equal(globalThis.__INERTIA_FORM_OPTIONS__[failure](), false));
        assert.match(open().textContent, /O cancelamento não foi concluído/);
    }
    await press('Voltar', open());
    assert.equal(open(), null);
    await view.unmount();
});

await test('a stuck cancellation can be looked up or sent again; a fresh one is only reloaded', async () => {
    const fresh = await render(nfsePage({ status: 'cancelando', environment: 'producao' }));
    assert.match(fresh.container.textContent, /Cancelamento em andamento/);
    assert.equal(button(QUERY, fresh.container), undefined);
    assert.ok(button('Atualizar', fresh.container));
    await fresh.unmount();

    const stuck = await render(nfsePage({ status: 'cancelando', environment: 'producao', is_stale: true }));
    assert.ok(button(QUERY, stuck.container));
    await press('Tentar cancelar novamente', stuck.container);
    await change(open().querySelector('input[maxlength="255"]'), 'Serviço não foi prestado.');
    await submit();
    const sent = { reason_code: '1', reason_text: 'Serviço não foi prestado.' };
    assert.deepEqual(calls(), [['post', '/erp/financeiro/faturamento/42/nfse/cancelamento', sent]]);
    await stuck.unmount();

    const beside = { nfse_test_documents: { 42: note({ id: 2, status: 'cancelando', is_stale: true }) } };
    const both = await render(nfsePage({ status: 'autorizada', environment: 'producao' }, beside));
    const section = both.container.querySelector('section[aria-label^="Nota de teste"]');
    assert.ok(button(QUERY, section));
    assert.equal(button('Tentar cancelar novamente', section), undefined);
    await both.unmount();
});
