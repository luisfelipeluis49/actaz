// Aprovações, Tarifas e Relatório (#395): what an administrator decides about the hours of the others,
// and what never reaches who is not one.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { act, installDom, mount } from './support/dom.mjs';
import {
    ALIAS,
    control,
    dialog,
    dismissToasts,
    field,
    fill,
    freezeClock,
    isThere,
    press,
    signIn,
    submit,
    takeCalls,
} from './support/finance.mjs';

freezeClock('2026-12-22T15:00:00Z');
installDom();
const React = await import('react');
const page = (name) => bundle(`resources/js/pages/Erp/Timesheets/${name}.tsx`, `hours-${name.toLowerCase()}`, ALIAS);
const { default: Approvals } = await page('Approvals');
const { default: Rates } = await page('Rates');
const { default: Report } = await page('Report');
const { default: BillingConfig } = await page('BillingConfig');

const firm = { name: 'Souza Advogados' };

async function show(component, props, { isAdministrator = true } = {}) {
    installDom();
    signIn('/erp/horas', ['timesheets.view'], { isAdministrator });
    globalThis.fetch = async () => ({ ok: false, status: 404, headers: new Map() });
    const element = (more) => React.createElement(component, { firm, ...props, ...more });
    const { container, rerender } = await mount(element());
    return { container, again: (more) => rerender(element(more)) };
}

const leave = (input) => act(() => input.dispatchEvent(new window.FocusEvent('focusout', { bubbles: true })));
const plain = (element) => element.textContent.replaceAll('\u00a0', ' ');
const main = (container) => plain(container.querySelector('main'));
const rows = (container) => [...container.querySelectorAll('main tbody tr')].map(plain);
const parts = (container) =>
    [...container.querySelectorAll('[aria-label="Partes do controle de horas"] a')].map((link) => [
        plain(link),
        link.getAttribute('href'),
    ]);

const waiting = (id, member, caseId, minutes) => ({
    id,
    legal_case_id: caseId,
    case_title: caseId === 4 ? 'Horas extras' : 'Locação comercial',
    worked_on: `2026-12-1${id}`,
    minutes,
    description: `Atividade ${id}`,
    billable: true,
    status: 'enviado',
    ...(member && { member_name: member }),
});
const WAITING = [
    waiting(5, 'Camila Prado', 4, 60),
    waiting(6, 'Tiago Moura', 14, 75),
    waiting(7, 'Camila Prado', 4, 45),
];

await test('approvals: one press approves, and the focus goes on to the next row', async () => {
    const { container, again } = await show(Approvals, { entries: WAITING });
    assert.match(main(container), /3 atividades esperam aprovação, 3h00 ao todo/);
    const first = 'Aprovar 1h00 de Camila Prado em Horas extras em 15/12/2026';
    await act(() => control(first, container).focus());
    await press(first, container);
    assert.deepEqual(takeCalls(), [['post', '/erp/horas/5/aprovacao', {}], ['reload']]);
    await again({ entries: WAITING.slice(1) });
    assert.equal(
        document.activeElement.getAttribute('aria-label'),
        'Aprovar 1h15 de Tiago Moura em Locação comercial em 16/12/2026',
    );
});

await test('approvals: a refusal is read, and the row stays', async () => {
    const { container } = await show(Approvals, { entries: WAITING });
    globalThis.__INERTIA_ERRORS__ = { sod: 'Você não pode aprovar as próprias horas.' };
    await press('Aprovar 1h15', container);
    assert.equal(takeCalls().length, 1, 'nothing is read again');
    assert.match(plain(document.body), /As horas não foram aprovadasVocê não pode aprovar as próprias horas\./);
    assert.equal(rows(container).length, 3);
    await dismissToasts();
});

await test('approvals: a person or a case narrows the list down on the spot', async () => {
    const { container } = await show(Approvals, { entries: WAITING });
    const [person, legalCase] = ['person', 'case'].map((name) => container.querySelector(`select[name="${name}"]`));
    await fill(person, 'Camila Prado');
    assert.equal(rows(container).length, 2);
    assert.match(main(container), /1h45 em 2 atividades/);
    await fill(legalCase, 'Locação comercial');
    assert.match(main(container), /Nada espera aprovação com estes filtros/);
    await act(() => [...container.querySelectorAll('button')].find((b) => plain(b) === 'Limpar filtros').click());
    assert.equal(rows(container).length, 3);
    assert.deepEqual(takeCalls(), [], 'the server is asked nothing');
});

await test('approvals: who is not an administrator sees no names, no rates and no report', async () => {
    const entries = [waiting(5, undefined, 4, 60)];
    const { container } = await show(Approvals, { entries }, { isAdministrator: false });
    assert.deepEqual(parts(container), [
        ['Minhas horas', '/erp/horas'],
        ['Aprovações', '/erp/horas/aprovacoes'],
    ]);
    assert.equal(isThere(container.querySelector('select[name="person"]')), false, 'there is nobody to choose');
    assert.deepEqual(rows(container), ['15 dezAtividade 5Horas extras1h00Aprovar']);
});

const RATES = {
    bands: [
        { id: 1, code: 'socio', name: 'Sócio' },
        { id: 2, code: 'associado', name: 'Associado' },
    ],
    members: [
        { id: 8, name: 'Helena Duarte', default_hourly_rate_cents: '165000', rate_band_id: 1 },
        { id: 9, name: 'Tiago Moura', default_hourly_rate_cents: null, rate_band_id: 2 },
    ],
    cases: [{ id: 14, title: 'Locação comercial' }],
};

await test('rates: a rate is written in reais and kept in cents', async () => {
    const { container } = await show(Rates, RATES);
    assert.match(main(container), /2 pessoas, 1 ainda sem tarifa/);
    await press('Alterar tarifa de Helena Duarte', container);
    assert.equal(field('Tarifa por hora (R$)', dialog()).value, '1.650,00');
    await press('Cancelar', dialog());
    await press('Alterar tarifa de Tiago Moura', container);
    const rate = () => field('Tarifa por hora (R$)', dialog());
    for (const wrong of ['45x', '500.00', '1.50', '-1,00', '250,']) {
        await fill(rate(), wrong);
        await leave(rate());
        assert.match(plain(dialog()), /Escreva um valor em reais, como 1\.500,00\./, wrong);
    }
    await fill(rate(), '1.450,50');
    await fill(field('Faixa', dialog()), '1');
    await submit();
    const sent = { membership_id: 9, rate_band_id: 1, hourly_rate_brl: '1.450,50' };
    assert.deepEqual(takeCalls(), [['post', '/erp/horas/tarifas/membros', sent]]);
    assert.equal(isThere(dialog()), false);
});

const CASE = { id: 4, title: 'Locação comercial' };
const CONFIG = {
    legal_case: CASE,
    config: { billing_mode: 'blended', blended_rate_cents: '150000', mask_rates: true },
    bands: [...RATES.bands, { id: 3, code: 'senior', name: 'Associado sênior' }],
    overrides: [
        { rate_band_id: 1, rate_cents: '50000' },
        { rate_band_id: 3, rate_cents: '2500000' },
    ],
    warning: false,
};

await test('the billing of a case shows and sends its rates in reais', async () => {
    const { container } = await show(BillingConfig, CONFIG);
    const one = () => field('Tarifa única (R$ por hora)', container);
    assert.equal(one().value, '1.500,00');
    assert.equal(field('Associado sênior', container).value, '25.000,00', 'a rate typed in the old way is noticed');
    assert.equal(field('Sócio', container).value, '500,00');
    assert.equal(field('Associado', container).value, '');
    assert.doesNotMatch(main(container), /centavos|blended/i);
    await fill(field('Associado', container), '500.00');
    await leave(field('Associado', container));
    assert.match(main(container), /Escreva um valor em reais, como 1\.500,00\./);
    await fill(field('Associado', container), '1.350,00');
    const form = container.querySelector('main form');
    await act(() => form.dispatchEvent(new window.Event('submit', { bubbles: true, cancelable: true })));
    const sent = {
        billing_mode: 'blended',
        blended_rate_brl: '1.500,00',
        mask_rates: true,
        overrides_brl: { 1: '500,00', 2: '1.350,00', 3: '25.000,00' },
    };
    assert.deepEqual(takeCalls(), [['post', '/erp/horas/processos/4/configuracao', sent]]);
});

await test('the billing of a case shows what the server refuses beside its field', async () => {
    const { container } = await show(BillingConfig, CONFIG);
    globalThis.__INERTIA_ERRORS__ = { blended_rate_brl: 'Informe a tarifa única.', 'overrides_brl.2': 'Alto demais.' };
    const form = container.querySelector('main form');
    await act(() => form.dispatchEvent(new window.Event('submit', { bubbles: true, cancelable: true })));
    const said = (name) => plain(document.getElementById(`${field(name, container).id}-error`));
    assert.equal(said('Tarifa única (R$ por hora)'), 'Informe a tarifa única.');
    assert.equal(said('Associado'), 'Alto demais.');
});

await test('rates: a new band gets its code from its name, and its tab comes to the front', async () => {
    const { container } = await show(Rates, RATES);
    await press('Nova faixa', container);
    await fill(field('Nome', dialog()), 'Associado sênior');
    await submit();
    const sent = { code: 'associado_senior', name: 'Associado sênior' };
    assert.deepEqual(takeCalls(), [['post', '/erp/horas/tarifas/faixas', sent]]);
    assert.equal(plain(container.querySelector('main [role="tab"][aria-selected="true"]')), 'Faixas');
    await press('Renomear faixa Associado', container);
    await fill(field('Nome', dialog()), 'Associado pleno');
    await submit();
    const renamed = { rate_band_id: 2, name: 'Associado pleno' };
    assert.deepEqual(takeCalls(), [['post', '/erp/horas/tarifas/faixas', renamed]], 'the code does not change');
});

const worked = (day, member, band, rate, amount) => ({
    date: day,
    description: 'Atividade jurídica',
    minutes: 90,
    billable: true,
    band,
    member_name: member,
    rate_cents: rate,
    amount_cents: amount,
});
const REPORT = {
    lines: [worked('2026-12-02', 'Helena Duarte', 'Sócio', '65000', '97500')],
    subtotals: [],
    total_hours: '1:30',
    billable_hours: '1:30',
    non_billable_hours: '0:00',
    total_amount_cents: '97500',
    masked: false,
    warning: false,
};
const REPORTED = {
    case_id: 14,
    report_title: 'Relatório de atividades jurídicas',
    report: REPORT,
    from: '1900-01-01',
    until: '2999-12-31',
};
const dates = (container) => ['from', 'until'].map((name) => container.querySelector(`input[name="${name}"]`));
const csv = async (container) => {
    await press('Mais', container);
    return control('Exportar CSV').getAttribute('href');
};

await test('report: a period nobody chose is empty, and every question names the case', async () => {
    const { container } = await show(Report, REPORTED);
    assert.match(main(container), /1h30 em 1 atividade, todo o período/);
    assert.deepEqual(
        dates(container).map(({ value }) => value),
        ['', ''],
    );
    assert.equal(await csv(container), '/erp/horas/relatorio.csv?case_id=14');
    await fill(dates(container)[0], '2026-12-01');
    assert.deepEqual(takeCalls(), [['get', '/erp/horas/relatorio', { from: '2026-12-01', case_id: '14' }]]);
    const { container: narrowed } = await show(Report, { ...REPORTED, from: '2026-12-01' });
    assert.match(main(narrowed), /1h30 em 1 atividade, desde 01\/12\/2026/);
    assert.equal(await csv(narrowed), '/erp/horas/relatorio.csv?case_id=14&from=2026-12-01');
});

await test('report: the other pages lead back to the case it was last about', async () => {
    const { container } = await show(Report, REPORTED);
    assert.deepEqual(parts(container).at(-1), ['Relatório', '/erp/horas/relatorio?case_id=14']);
});

await test('report: the name of who worked is for the screen, not for the paper the client gets', async () => {
    const { container } = await show(Report, REPORTED);
    assert.deepEqual(rows(container), ['2 dezHelena DuarteAtividade jurídicaSócioR$ 650,00R$ 975,001h30']);
    const cell = (text) => [...container.querySelectorAll('tbody p')].find((part) => plain(part) === text).className;
    assert.match(cell('Helena Duarte'), /print:hidden/);
    assert.match(cell('Atividade jurídica'), /hidden.*print:block/);
});

await test('report: a masked case shows no people and no rates, and says so', async () => {
    const lines = [worked('2026-12-02', null, '', null, null)];
    const subtotals = [{ band: 'Sócio', hours: '1:30', rate_cents: '65000', amount_cents: '97500' }];
    const { container } = await show(Report, {
        ...REPORTED,
        report: { ...REPORT, lines, subtotals, masked: true, warning: true },
    });
    assert.deepEqual(rows(container), ['2 dezAtividade jurídica1h30', 'SócioR$ 650,00R$ 975,001h30']);
    assert.match(main(container), /sem expor a remuneração interna/);
    assert.match(main(container), /Subtotais por faixa/);
});

await test('report: with nothing approved it leads to the approvals', async () => {
    const { container } = await show(Report, { ...REPORTED, report: { ...REPORT, lines: [] } });
    assert.match(main(container), /Nenhuma hora aprovada neste período/);
    assert.equal(control('Ver aprovações', container).getAttribute('href'), '/erp/horas/aprovacoes');
});
