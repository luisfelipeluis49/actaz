// Início (#392): the day's numbers, lists and agenda, and what someone without a permission sees.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { act, installDom, mount } from './support/dom.mjs';
import { setPage } from './support/inertia-stub.mjs';

const STUB = { '@inertiajs/react': 'tests/support/inertia-stub.mjs' };

installDom();
const React = await import('react');
const { default: Dashboard } = await bundle('resources/js/pages/Erp/Dashboard.tsx', 'ui-home', STUB);
const words = await bundle('resources/js/i18n/inicio.ts', 'ui-home-i18n');
const h = React.createElement;

const TODAY = '2027-03-10';
const DAYS = ['10', '11', '12', '13', '14', '15', '16'].map((day) => `2027-03-${day}`);
const WEEK = ['08', '09', '10', '11', '12', '13', '14'].map((day) => `2027-03-${day}`);
const counts = (days, values) => days.map((date, index) => ({ date, count: values[index] }));

const KPIS = {
    fatal_deadlines: {
        count: 3,
        overdue: 0,
        next_date: '2027-03-11',
        days: counts(DAYS, [0, 2, 0, 0, 0, 1, 0]),
    },
    new_publications: { count: 5, days: counts(DAYS, [0, 0, 1, 0, 0, 0, 2]) },
    hours_week: {
        minutes: 1880,
        days: WEEK.map((date, index) => ({ date, minutes: [480, 510, 890, 0, 0, 0, 0][index] })),
    },
    receivables_30d: { amount_cents: 18_430_000, overdue_cents: 2_210_000, count: 9 },
    reviews_pending: { count: 1 },
    stalled_cases: { count: 2 },
};

const deadline = (id, extra) => ({
    id,
    title: `Prazo ${id}`,
    case: { id: 40 + id, label: '1004512-33.2026.8.26.0100', is_sealed: false },
    fatal_date: '2027-03-12',
    internal_date: '2027-03-11',
    days_left: 2,
    state: 'warning',
    href: `/erp/juridico/prazos/${id}`,
    ...extra,
});

const item = (id, extra) => ({
    id,
    kind: 'appointment',
    title: `Compromisso ${id}`,
    date: TODAY,
    starts_at: `${TODAY}T09:30:00-03:00`,
    ends_at: null,
    location: null,
    case_label: null,
    done: false,
    href: '/erp/juridico/agenda',
    ...extra,
});

const PROPS = {
    firm: { id: 1, name: 'Escritório Exemplo', slug: 'exemplo' },
    today: { date: TODAY, period: 'manha', first_name: 'Helena', recess: false },
    kpis: KPIS,
    deadlines_waiting: 0,
    deadlines: [
        deadline(1, { state: 'overdue', days_left: -3, fatal_date: '2027-03-07' }),
        deadline(2, { case: { id: 9, label: 'Caso sigiloso', is_sealed: true } }),
    ],
    publications: [
        {
            id: 7,
            case_label: '5001122-90.2026.4.03.6100',
            court: 'TRF3',
            kind: 'Despacho',
            published_on: '2027-03-09',
            is_new: true,
            href: '/erp/juridico/publicacoes/7',
        },
    ],
    agenda: [item(1), item(2, { kind: 'task', title: 'Revisar minuta', starts_at: null, done: true })],
    agenda_span: 'hoje',
    agenda_until: TODAY,
    stagnation_alerts: null,
    publication_ops: null,
};

const ADMIN = {
    user: { name: 'Helena Duarte', email: 'helena@exemplo.test' },
    permissions: [],
    is_administrator: true,
};

async function home(props = {}, auth = ADMIN) {
    installDom();
    setPage({ url: '/erp', props: { auth } });
    return (await mount(h(Dashboard, { ...PROPS, ...props }))).container.querySelector('main');
}

const visits = () => globalThis.__INERTIA_CALLS__;
const section = (main, title) =>
    [...main.querySelectorAll('section')].find((part) => part.querySelector('h2')?.textContent.startsWith(title));
const tiles = (main) => [...main.querySelectorAll('section[aria-label="Indicadores"] li a')];
const labels = (main) => tiles(main).map((tile) => tile.firstElementChild.textContent);

await test('Início greets the person, with the day above the greeting', async () => {
    const main = await home();
    assert.equal(main.querySelector('h1').textContent, 'Bom dia, Helena');
    assert.equal(main.querySelector('h1').previousElementSibling.textContent, 'Quarta-feira, 10 de março');
    const recess = await home({ today: { ...PROPS.today, date: '2027-01-08', recess: true } });
    assert.match(recess.querySelector('header').textContent, /suspensos até 20 de janeiro \(CPC, art\. 220\)/);
});

await test('indicators: four, each a link that says in words what its small chart shows', async () => {
    const main = await home();
    assert.deepEqual(labels(main), [
        'Prazos fatais · 7 dias',
        'Intimações não lidas',
        'Horas na semana',
        'A receber · 30 dias',
    ]);
    const [fatal, publications, hours, money] = tiles(main);
    assert.equal(fatal.getAttribute('href'), '/erp/juridico/prazos');
    const details = main.ownerDocument.getElementById(fatal.getAttribute('aria-describedby'));
    assert.match(details.textContent, /11\/03: 2 prazos/);
    assert.equal(details.hidden, true, 'read through aria-describedby only');
    assert.equal(fatal.querySelector('[aria-hidden="true"]').children.length, 7);
    assert.match(hours.textContent, /31h20.*14h50 hoje/);
    assert.match(money.textContent, /R\$\s184,3\smil.*Além de R\$\s22,1\smil em atraso/);
    assert.equal(publications.getAttribute('href'), '/erp/juridico/publicacoes?status=new', 'the ones it counts');
    assert.equal(money.getAttribute('href'), '/erp/financeiro/titulos?kind=receber');
});

await test('money is short on a tile, and exact below a thousand', () => {
    assert.match(words.shortMoney(18_430_000), /^R\$\s184,3\smil$/);
    assert.match(words.shortMoney(95_050), /^R\$\s950,50$/);
    assert.match(words.shortMoney(0), /^R\$\s0,00$/);
    const hint = words.inicioText.kpis.receivablesHint;
    assert.equal(hint(0, 0), 'Nada a vencer nem em atraso');
    assert.match(hint(0, 95_050), /^Além de R\$\s950,50 em atraso$/);
    assert.equal(hint(1, 0), 'Em 1 título, nada em atraso');
});

await test('indicators: the numbers of the bars are drawn, not only told to the pointer', async () => {
    const [fatal, , hours] = tiles(await home());
    const drawn = (tile) => [...tile.querySelectorAll('[aria-hidden="true"] > span > span:first-child')];
    assert.deepEqual(
        drawn(fatal).map((number) => number.textContent),
        ['', '2', '', '', '', '1', ''],
    );
    assert.deepEqual(
        drawn(hours).map((number) => number.textContent),
        ['8h', '8h30', '14h50', '', '', '', ''],
    );
    assert.ok(drawn(fatal)[1].className.includes('group-focus-visible/stat:opacity-100'));
});

await test('indicators: the ones a person may not see leave no gap', async () => {
    const main = await home({ kpis: { ...KPIS, hours_week: null, receivables_30d: null } });
    assert.deepEqual(labels(main), [
        'Prazos fatais · 7 dias',
        'Intimações não lidas',
        'Prazos para revisar',
        'Processos parados',
    ]);
    const nothing = Object.fromEntries(Object.keys(KPIS).map((name) => [name, null]));
    assert.equal(tiles(await home({ kpis: nothing })).length, 0);
});

await test('indicators: pointing at a day tells its number where the hint was', async () => {
    const main = await home();
    const [fatal] = tiles(main);
    const second = fatal.querySelector('[aria-hidden="true"]').children[1];
    assert.match(fatal.textContent, /O próximo é em 11\/03/);
    await act(() => second.dispatchEvent(new window.PointerEvent('pointerover', { bubbles: true })));
    assert.match(fatal.textContent, /qui\.?, 11\/03: 2 prazos/);
    await act(() =>
        second.parentElement.dispatchEvent(
            new window.PointerEvent('pointerout', { bubbles: true, relatedTarget: document.body }),
        ),
    );
    assert.match(fatal.textContent, /O próximo é em 11\/03/);
});

await test('deadlines: late ones say so, sealed cases are marked, an empty list offers the next step', async () => {
    const main = await home();
    const rows = [...section(main, 'Próximos prazos').querySelectorAll('li')];
    assert.match(rows[0].textContent, /Prazo 1.*Venceu há 3 dias/);
    assert.match(rows[1].textContent, /Segredo de justiça.*Fatal em 2 dias/);
    assert.equal(rows[0].querySelector('a').getAttribute('href'), '/erp/juridico/prazos/1');
    const empty = section(await home({ deadlines: [] }), 'Próximos prazos');
    assert.equal(empty.querySelector('a[href="/erp/juridico/prazos/novo"]').textContent, 'Novo prazo');
    const reader = { ...ADMIN, is_administrator: false };
    assert.equal(
        section(await home({ deadlines: [] }, reader), 'Próximos prazos').querySelector('a[href$="/novo"]'),
        null,
        'only for who may create one',
    );
});

await test('badges of a deadline follow the state the server worked out', () => {
    const says = (extra) => words.deadlineBadge(deadline(1, extra), TODAY);
    assert.equal(says({ state: 'overdue', days_left: -1 }), 'Venceu ontem');
    assert.equal(says({ state: 'fatal', days_left: 0 }), 'Vence hoje');
    assert.equal(says({ state: 'warning', days_left: 1 }), 'Fatal amanhã');
    assert.equal(says({ state: 'ok', days_left: 20, internal_date: '2027-03-09' }), 'Interno vencido');
    assert.equal(says({ state: 'ok', days_left: 20, internal_date: TODAY }), 'Interno hoje');
    assert.equal(says({ state: 'ok', days_left: 20, internal_date: '2027-03-20' }), 'No prazo');
});

await test('assistant: a request goes from the card, and a suggestion only fills the field', async () => {
    const main = await home();
    const card = section(main, 'Assistente jurídico');
    const suggestion = [...card.querySelectorAll('button')].find((button) => button.textContent.includes('vence'));
    await act(() => suggestion.click());
    assert.equal(card.querySelector('input').value, 'O que vence esta semana?');
    assert.equal(document.activeElement, card.querySelector('input'));
    assert.deepEqual(visits(), [], 'nothing is sent before the person says so');
    await act(() => card.querySelector('form').requestSubmit());
    assert.deepEqual(visits(), [
        ['post', '/erp/juridico/agentes', { prompt: 'O que vence esta semana?', routing_mode: 'automatico' }],
    ]);
    const reader = { ...ADMIN, is_administrator: false };
    assert.equal(section(await home({}, reader), 'Assistente jurídico'), undefined);
});

await test('agenda: another period asks for the agenda only, and long lists lead to the agenda', async () => {
    const main = await home();
    const agenda = section(main, 'Agenda de hoje');
    assert.match(agenda.querySelector('li a').textContent, /^09:30 · Compromisso 1$/);
    assert.match(agenda.querySelectorAll('li a')[1].textContent, /Revisar minuta \(Concluído\)$/);
    const month = [...agenda.querySelectorAll('button')].find((button) => button.textContent === 'Mês');
    await act(() => month.click());
    assert.equal(month.getAttribute('aria-pressed'), 'true', 'the choice shows before the answer');
    assert.deepEqual(visits(), [['get', '/erp', { agenda: 'mes' }]]);
    const { onFinish } = globalThis.__INERTIA_OPTIONS__;
    await act(() => onFinish({ interrupted: true }));
    assert.equal(month.getAttribute('aria-pressed'), 'true', 'another choice took its place');
    await act(() => onFinish({ interrupted: false }));
    assert.equal(month.getAttribute('aria-pressed'), 'false', 'no answer: back to what is on the screen');
    const onDay15 = { date: '2027-03-15', starts_at: '2027-03-15T09:30:00-03:00' };
    const many = Array.from({ length: 12 }, (_, index) => item(index + 1, onDay15));
    const month30 = { agenda: many, agenda_span: 'mes', agenda_until: '2027-04-08' };
    const longer = section(await home(month30), 'Agenda dos próximos 30 dias');
    assert.equal(longer.querySelectorAll('li').length, 9);
    assert.match(longer.querySelector('li a').textContent, /^seg\.?, 15\/03 · 09:30 · Compromisso 1$/);
    const rest = [...longer.querySelectorAll('a')].find((link) => link.textContent === 'Mais 3 na agenda');
    assert.equal(
        rest.getAttribute('href'),
        '/erp/juridico/agenda?area=all&assignee=me&view=list&from=2027-03-10&to=2027-04-08',
    );
});

await test('agenda: an item says what it is, and until when if it began on another day', async () => {
    const since = (extra) => item(1, { starts_at: '2027-03-09T23:00:00-03:00', ...extra });
    const agenda = [
        since({ ends_at: `${TODAY}T13:00:00-03:00`, location: 'Sala 2' }),
        since({ id: 2, ends_at: '2027-03-11T09:00:00-03:00' }),
        item(3, { kind: 'task', starts_at: null, case_label: 'Ação de cobrança' }),
        item(4, { kind: 'hearing', title: 'Audiência de instrução' }),
    ];
    const items = [...section(await home({ agenda }), 'Agenda de hoje').querySelectorAll('li')];
    assert.deepEqual(
        items.map((row) => row.querySelector('a').textContent),
        ['até 13:00 · Compromisso 1', 'Compromisso 1', 'Compromisso 3', '09:30 · Audiência de instrução'],
    );
    assert.deepEqual(
        items.map((row) => row.querySelector('p')?.textContent),
        ['Compromisso · Sala 2', 'Compromisso', 'Tarefa · Ação de cobrança', undefined],
    );
});

await test('publications: a read one is told apart by more than a colour', async () => {
    const [unread] = PROPS.publications;
    const publications = [unread, { ...unread, id: 8, is_new: false }];
    const rows = [...section(await home({ publications }), 'Intimações').querySelectorAll('li')];
    assert.match(rows[0].textContent, /^Não lida/);
    assert.ok(rows[0].querySelector('a').className.includes('font-semibold'));
    assert.ok(rows[1].querySelector('a').className.includes('font-normal'));
});

await test('someone without access to any block is told why the page is empty', async () => {
    const kpis = Object.fromEntries(Object.keys(KPIS).map((name) => [name, null]));
    const none = { kpis, deadlines: null, publications: null, agenda: null };
    const reader = { ...ADMIN, is_administrator: false };
    assert.match((await home(none, reader)).textContent, /Fale com quem administra o sistema/);
    assert.doesNotMatch((await home()).textContent, /Fale com quem administra/);
});

await test('blocks without permission or without news are not there', async () => {
    const main = await home({ deadlines: null, publications: null, agenda: null });
    for (const title of ['Próximos prazos', 'Intimações', 'Agenda', 'Prazos para revisar', 'Meus processos parados']) {
        assert.equal(section(main, title), undefined, title);
    }
    const quiet = {
        publication_ops: { my_pending_reviews: 0, my_reviews: [], stale_tribunals: [], unsearched_cases: 0 },
    };
    assert.equal(section(await home(quiet), 'Prazos para revisar'), undefined);
});

await test('cases that the import cannot search for are counted, also when every tribunal is fresh', async () => {
    const ops = (count) => ({
        publication_ops: { my_pending_reviews: 0, my_reviews: [], stale_tribunals: [], unsearched_cases: count },
    });
    assert.match((await home(ops(1))).textContent, /1 processo não é buscado pelo número nas publicações/);
    assert.match((await home(ops(3))).textContent, /3 processos não são buscados pelo número nas publicações/);
    assert.doesNotMatch((await home(ops(0))).textContent, /pelo número nas publicações/);
});

await test('the start page counts every deadline without a responsible person, not only the listed ones', async () => {
    const page = await home({ deadlines_waiting: 9 });
    const link = page.querySelector('a[href="/erp/juridico/prazos?needs_assignee=true"]');
    assert.equal(link.textContent, '9 prazos em aberto precisam de responsável');
    const quiet = await home();
    assert.equal(quiet.querySelector('a[href="/erp/juridico/prazos?needs_assignee=true"]') === null, true);
});
