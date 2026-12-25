// The answers for one note in the NFS-e preview, and the ISS of the city beside the one of ActaZ (#459).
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
const page = await bundle('resources/js/pages/Erp/Finance/Invoicing.tsx', 'ui-nfse-note-questions', alias);
const settingsPage = await bundle('resources/js/pages/Erp/Adm/Impostos/Config.tsx', 'ui-nfse-partnership', alias);

const CITY_SETTINGS = {
    enabled: true,
    cnpj: '11222333000181',
    municipality_ibge: '3550308',
    op_simp_nac: '1',
    reg_esp_trib: '6',
};
const PAST_MONTH = { first: '2027-03-01', last: '2027-03-31', required: true };
const LATE = 'O prazo para converter este RPS em nota terminou em 14/03/2027.';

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
    return mount(React.createElement(page.default, { firm: { name: 'Escritório' }, ...props }));
}

/** The page with the tax settings. */
async function renderSettings(settings) {
    await (await render()).unmount();
    const props = taxSettingsProps({ nfse_settings: { ...CITY_SETTINGS, ...settings } });
    return mount(React.createElement(settingsPage.default, props));
}

/** Answers like the server: the preview carries back the answers it was asked for. */
function serve(previewFor) {
    const asked = [];
    globalThis.fetch = async (url) => {
        const query = new URL(url, 'http://localhost').searchParams;
        const answers = { service_date: query.get('service_date'), fixed_iss_form: query.get('fixed_iss_form') };
        asked.push(answers);
        return { ok: true, json: async () => ({ ...PREVIEW, answers, ...previewFor(answers) }) };
    };
    return asked;
}

async function openPreview(view) {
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
const confirmButton = (dialog) => [...dialog.querySelectorAll('button')].at(-1);

async function change(element, value) {
    await act(() => {
        Reflect.set(Object.getPrototypeOf(element), 'value', value, element);
        element.dispatchEvent(new window.Event('input', { bubbles: true }));
        element.dispatchEvent(new window.Event('change', { bubbles: true }));
    });
}

const questions = (change) => ({ ...PREVIEW.note_questions, ...change });

await test('a past month asks for the day of the service, and the day goes with the confirmation', async () => {
    const realFetch = globalThis.fetch;
    const asked = serve(({ service_date: day }) => ({
        note_questions: questions({ service_date: PAST_MONTH, late_notice: day ? LATE : null }),
        blocking_issues: day ? [] : ['Informe na prévia o dia do serviço.'],
        can_issue: Boolean(day),
    }));
    const view = await render();
    const dialog = await openPreview(view);
    const day = field(dialog, 'Dia do serviço');
    assert.deepEqual([day.value, day.min, day.max, day.required], ['', '2027-03-01', '2027-03-31', true]);
    assert.ok(confirmButton(dialog).disabled);

    // A day outside the month stays on the screen, with the reason, and is not sent.
    await change(day, '2027-04-02');
    assert.match(dialog.textContent, /Informe um dia entre 01\/03\/2027 e 31\/03\/2027/);
    assert.equal(asked.length, 1);
    assert.ok(confirmButton(dialog).disabled);

    await change(day, '2027-03-04');
    assert.deepEqual(asked.at(-1), { service_date: '2027-03-04', fixed_iss_form: null });
    assert.ok(dialog.textContent.includes(LATE));
    await act(() => confirmButton(dialog).click());
    const [method, url] = globalThis.__INERTIA_CALLS__.at(-1);
    const sent = globalThis.__INERTIA_DATA__;
    assert.deepEqual([method, url], ['post', '/erp/financeiro/faturamento/42/nfse/emissao']);
    assert.deepEqual([sent.service_date, sent.late_notice_seen], ['2027-03-04', true]);
    assert.equal('fixed_iss_form' in sent, false);
    globalThis.fetch = realFetch;
    await view.unmount();
});

await test('an answer that the shown preview does not have yet cannot be confirmed', async () => {
    const realFetch = globalThis.fetch;
    const optional = { ...PAST_MONTH, last: '2027-03-05', required: false };
    serve(() => ({ note_questions: questions({ service_date: optional }) }));
    const view = await render();
    const dialog = await openPreview(view);
    assert.equal(confirmButton(dialog).disabled, false);
    assert.equal(field(dialog, 'Dia do serviço').required, false);

    let answer;
    globalThis.fetch = () => new Promise((resolve) => (answer = resolve));
    await change(field(dialog, 'Dia do serviço'), '2027-03-02');
    assert.ok(confirmButton(dialog).disabled);
    const answers = { service_date: '2027-03-02', fixed_iss_form: null };
    const loaded = { ...PREVIEW, answers, note_questions: questions({ service_date: optional }) };
    await act(() => answer({ ok: true, json: async () => loaded }));
    assert.equal(confirmButton(dialog).disabled, false);
    globalThis.fetch = realFetch;
    await view.unmount();
});

await test('after the city refuses zero, a person chooses the next form of a fixed ISS', async () => {
    const realFetch = globalThis.fetch;
    const asked = serve(({ fixed_iss_form: form }) => ({
        note_questions: questions({ fixed_iss: { zero_refused_on: '2027-03-05' } }),
        can_issue: Boolean(form),
    }));
    const view = await render();
    const dialog = await openPreview(view);
    const rate = field(dialog, 'Alíquota do ISS fixo');
    assert.equal(rate.value, '');
    assert.match(dialog.textContent, /recusou a alíquota 0,00 em 05\/03\/2027/);
    await change(rate, 'five');
    assert.deepEqual(asked.at(-1), { service_date: null, fixed_iss_form: 'five' });
    await act(() => confirmButton(dialog).click());
    const sent = globalThis.__INERTIA_DATA__;
    assert.equal(sent.fixed_iss_form, 'five');
    assert.equal('service_date' in sent || 'late_notice_seen' in sent, false);
    globalThis.fetch = realFetch;
    await view.unmount();
});

await test('a note without questions shows none and sends no answer', async () => {
    const realFetch = globalThis.fetch;
    serve(() => ({}));
    const view = await render();
    const dialog = await openPreview(view);
    assert.doesNotMatch(dialog.textContent, /Sobre esta nota/);
    await act(() => confirmButton(dialog).click());
    const sent = Object.keys(globalThis.__INERTIA_DATA__);
    for (const name of ['service_date', 'fixed_iss_form', 'late_notice_seen']) assert.ok(!sent.includes(name), name);
    globalThis.fetch = realFetch;
    await view.unmount();
});

await test('the settings of a partnership say which form the city accepted, and when', async () => {
    const states = [
        [{}, 'nenhum teste foi aceito ainda'],
        [{ fixed_iss_zero_refused_on: '2027-03-05' }, 'recusou a alíquota 0,00 em 05/03/2027'],
        [
            { fixed_iss_form: 'five', fixed_iss_form_accepted_on: '2027-03-06' },
            'aceitou a alíquota 0,05 em um teste em 06/03/2027',
        ],
    ];
    for (const [settings, expected] of states) {
        const view = await renderSettings(settings);
        assert.ok(view.container.textContent.includes(expected), expected);
        await view.unmount();
    }
    const ordinary = await renderSettings({ reg_esp_trib: '0' });
    assert.doesNotMatch(ordinary.container.textContent, /nenhum teste foi aceito/);
    await ordinary.unmount();
});

await test('another ISS on the note is a warning with both amounts', async () => {
    const note = {
        id: 9,
        invoice_id: EMITTED_INVOICE.id,
        environment: 'producao',
        status: 'autorizada',
        nfse_number: '77',
        differing_iss_cents: '5000',
        announced_iss_cents: '4674',
    };
    const shown = await render({}, { nfse_documents: { [EMITTED_INVOICE.id]: note } });
    const text = shown.container.textContent.replaceAll('\u00a0', ' ');
    for (const part of [
        'calculou R$ 50,00 de ISS',
        'conta do ActaZ é R$ 46,74',
        'A nota vale',
        'Seu contador decide',
    ]) {
        assert.ok(text.includes(part), part);
    }
    await shown.unmount();
    const same = await render({}, { nfse_documents: { [EMITTED_INVOICE.id]: { ...note, differing_iss_cents: null } } });
    assert.doesNotMatch(same.container.textContent, /Seu contador decide/);
    await same.unmount();
});
