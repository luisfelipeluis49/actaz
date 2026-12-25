// Minhas horas (#395): the week in seven days, and hours that are recorded, changed, sent and removed
// without leaving it.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { installDom, mount } from './support/dom.mjs';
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
const { default: Week } = await bundle('resources/js/pages/Erp/Timesheets/Index.tsx', 'hours-week', ALIAS);
const { parseDuration } = await bundle('resources/js/components/timesheets/hours.ts', 'hours-format');

const entry = (id, day, minutes, more = {}) => ({
    id,
    legal_case_id: 4,
    case_title: 'Horas extras de motoristas',
    worked_on: day,
    minutes,
    description: `Atividade ${id}`,
    billable: true,
    status: 'rascunho',
    ...more,
});
const ENTRIES = [
    entry(3, '2026-12-22', 95),
    entry(2, '2026-12-21', 60, { billable: false, status: 'enviado' }),
    entry(1, '2026-12-21', 120, { status: 'aprovado', amount_cents: '104000' }),
];
const CASES = [
    { id: 4, title: 'Horas extras de motoristas' },
    { id: 14, title: 'Locação comercial' },
];

const WEEK = { week: '2026-12-21', older_drafts: null };

async function open(props = {}) {
    installDom();
    signIn('/erp/horas', ['timesheets.view']);
    const page = {
        firm: { name: 'Souza Advogados' },
        cases: CASES,
        entries: ENTRIES,
        is_admin: false,
        ...WEEK,
        ...props,
    };
    const { container } = await mount(React.createElement(Week, page));
    return container;
}

const plain = (element) => element.textContent.replaceAll('\u00a0', ' ');
const main = (container) => plain(container.querySelector('main'));
const rows = (container) => [...container.querySelectorAll('tbody tr')].map(plain);
const refuse = (errors) => {
    globalThis.__INERTIA_ERRORS__ = errors;
};

await test('hours: a duration is read as the server reads it', () => {
    const taken = { '1h30': 90, '1:30': 90, 90: 90, '2h': 120, '24:00': 1440, ' 1H 05 ': 65 };
    for (const [typed, minutes] of Object.entries(taken)) assert.equal(parseDuration(typed), minutes, typed);
    for (const typed of ['', '0', '1:3', '1h3', '1.5', '1441', '1:60', '1h99', '+1h', '-30']) {
        assert.equal(parseDuration(typed), null, typed);
    }
});

await test('hours: the week says how long each day was, and what is still a draft', async () => {
    const container = await open();
    assert.match(main(container), /4h35 nesta semana, 1h35 ainda em rascunho/);
    assert.match(main(container), /semana de 21 a 27 de dezembro4h35Faturáveis3h35Não faturáveis1h00/);
    const days = [...container.querySelectorAll('[aria-label="Resumo da semana"] button')];
    assert.equal(days.length, 7);
    assert.deepEqual(
        days.slice(0, 3).map((day) => day.getAttribute('aria-label')),
        [
            'Registrar horas em segunda-feira, 21 de dezembro: 3 horas',
            'Registrar horas em hoje, terça-feira, 22 de dezembro: 1 hora e 35 minutos',
            'Registrar horas em quarta-feira, 23 de dezembro: nada',
        ],
    );
    assert.deepEqual(rows(container), [
        'Hoje, terça-feira, 22 de dezembro1h35',
        'Horas extras de motoristasAtividade 3Rascunho1h35Enviar',
        'segunda-feira, 21 de dezembro3h00',
        'Horas extras de motoristasAtividade 2Enviado1h00Não faturável',
        'Horas extras de motoristasAtividade 1Aprovado2h00R$ 1.040,00',
    ]);
});

await test('hours: new hours are a dialog that says what the day comes to', async () => {
    const container = await open();
    await press('Registrar horas', container);
    assert.equal(field('Data', dialog()).value, '2026-12-22', 'it starts today');
    const groups = [...field('Processo', dialog()).querySelectorAll('optgroup')];
    assert.deepEqual(
        groups.map((group) => [group.label, plain(group)]),
        [
            ['Usados nesta semana', 'Horas extras de motoristas'],
            ['Outros processos', 'Locação comercial'],
        ],
    );
    await fill(field('Processo', dialog()), '14');
    await fill(field('Duração', dialog()), '45');
    assert.match(plain(dialog()), /45 minutos, 2h20 no dia/);
    await fill(field('O que foi feito', dialog()), 'Minuta da réplica');
    await submit();
    const sent = {
        legal_case_id: 14,
        worked_on: '2026-12-22',
        duration: '0h45',
        description: 'Minuta da réplica',
        billable: true,
    };
    assert.deepEqual(takeCalls(), [['post', '/erp/horas', sent], ['reload']], 'the week on screen is read again');
    assert.equal(isThere(dialog()), false);
    assert.equal(plain(document.body).includes('Horas salvas'), false, 'the new row says it');
});

await test('hours: a pressed day takes the hours, and hours of another week are not lost from sight', async () => {
    const container = await open();
    await press('Registrar horas em quarta-feira, 23 de dezembro', container);
    assert.equal(field('Data', dialog()).value, '2026-12-23');
    await fill(field('Data', dialog()), '2026-12-14');
    await fill(field('Duração', dialog()), 'duas horas');
    refuse({ duration: 'Informe a duração como 1h30, 1:30 ou 90.' });
    await submit();
    assert.equal(takeCalls()[0][2].duration, 'duas horas', 'what is not understood is for the server to refuse');
    assert.equal(field('Duração', dialog()).getAttribute('aria-invalid'), 'true');
    assert.match(plain(dialog()), /Informe a duração como 1h30/);
    refuse(undefined);
    await submit();
    assert.match(plain(document.body), /Horas salvas em 14\/12\/2026.*é de outra semana\. Use os botões de semana/);
    await dismissToasts();
});

await test('hours: what is not approved yet can be changed', async () => {
    const container = await open();
    assert.equal(isThere(control('Ações de 2h00', container)), false, 'approved hours are closed');
    await press('Ações de 1h00 em Horas extras de motoristas', container);
    await press('Editar');
    assert.equal(field('Duração', dialog()).value, '1h00');
    assert.match(plain(dialog()), /1 hora, 3h00 no dia/, 'its own minutes count once');
    await fill(field('Duração', dialog()), '1:15');
    await submit();
    const [[method, url, data]] = takeCalls();
    assert.deepEqual([method, url, data.duration, data.billable], ['put', '/erp/horas/2', '1h15', false]);
});

await test('hours: a draft is sent from its row, and a refusal is read there', async () => {
    const container = await open();
    refuse({ status: 'Somente rascunhos podem ser enviados.' });
    await press('Enviar para aprovação 1h35 em Horas extras de motoristas', container);
    assert.deepEqual(takeCalls(), [['post', '/erp/horas/3/enviar', {}]], 'nothing is read again');
    assert.match(plain(document.body), /As horas não foram enviadasSomente rascunhos podem ser enviados\./);
    refuse(undefined);
    await press('Enviar para aprovação 1h35 em Horas extras de motoristas', container);
    assert.deepEqual(takeCalls(), [['post', '/erp/horas/3/enviar', {}], ['reload']]);
    await dismissToasts();
});

await test('hours: removing asks first', async () => {
    const container = await open();
    await press('Ações de 1h35 em Horas extras de motoristas', container);
    await press('Excluir');
    assert.match(plain(dialog()), /1h35 em Horas extras de motoristas, em 22\/12\/2026\. Não dá para desfazer\./);
    assert.deepEqual(takeCalls(), []);
    await press('Excluir horas', dialog());
    assert.deepEqual(takeCalls(), [['delete', '/erp/horas/3', {}], ['reload']]);
});

await test('hours: who follows no active case is told why nothing can be recorded', async () => {
    const container = await open({ cases: [], entries: [] });
    assert.equal(isThere(control('Registrar horas', container)), false);
    assert.equal(container.querySelectorAll('[aria-label="Resumo da semana"] button').length, 0);
    assert.match(main(container), /As horas são sempre de um processo ativo que você acompanha\./);
});

const hrefOf = (name, container) => control(name, container)?.getAttribute('href');

await test('hours: other weeks are one press away, and this one says it is the current one', async () => {
    const container = await open();
    assert.equal(hrefOf('Semana anterior', container), '/erp/horas?semana=2026-12-14');
    assert.equal(hrefOf('Próxima semana', container), '/erp/horas?semana=2026-12-28');
    assert.equal(isThere(control('Semana atual', container)), false);
    assert.equal(main(container).includes('em rascunho de'), false, 'no older drafts, no notice');
});

await test('hours: an earlier week is named, and new hours start in it', async () => {
    const entries = [entry(9, '2026-11-30', 60)];
    const container = await open({ week: '2026-11-30', entries });
    assert.match(main(container), /1h00 na semana de 30 de novembro a 6 de dezembro, 1h00 ainda em rascunho/);
    assert.equal(hrefOf('Semana atual', container), '/erp/horas');
    const day = 'Registrar horas em segunda-feira, 30 de novembro: 1 hora';
    assert.equal(isThere(control(day, container)), true);
    await press('Registrar horas', container);
    assert.equal(field('Data', dialog()).value, '2026-11-30');
    await fill(field('Processo', dialog()), '4');
    await fill(field('Duração', dialog()), '30');
    await submit();
    takeCalls();
    assert.equal(plain(document.body).includes('Horas salvas em'), false, 'they are in the week on screen');
    const empty = await open({ week: '2026-11-30', entries: [] });
    assert.match(main(empty), /Nenhuma hora registrada na semana de 30 de novembro a 6 de dezembro/);
});

await test('hours: drafts of earlier weeks are announced, with the way to them', async () => {
    const container = await open({ older_drafts: { count: 3, minutes: 150, latest_on: '2026-12-10' } });
    assert.match(main(container), /Há 3 registros em rascunho de semanas anteriores \(2h30\)/);
    assert.match(main(container), /não vão para aprovação nem para a fatura/);
    const link = 'Ver a semana de 7 a 13 de dezembro';
    assert.equal(hrefOf(link, container), '/erp/horas?semana=2026-12-10');
    const one = await open({ older_drafts: { count: 1, minutes: 60, latest_on: '2025-12-30' } });
    assert.match(main(one), /Há 1 registro em rascunho de uma semana anterior \(1h00\)/);
    assert.match(main(one), /Ver a semana de 29 de dezembro de 2025 a 4 de janeiro/);
});
