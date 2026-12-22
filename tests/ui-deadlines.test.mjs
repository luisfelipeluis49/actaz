// The deadline pages (#395): the list and its calculation rooms, one deadline's steps, and the live preview.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { act, installDom, mount } from './support/dom.mjs';
import { setPage } from './support/inertia-stub.mjs';

installDom();
const React = await import('react');
const h = React.createElement;
const alias = { '@inertiajs/react': 'tests/support/inertia-visits-stub.mjs' };
const PAGES = 'resources/js/pages/Erp/Law/Deadlines';
const { default: IndexPage } = await bundle(`${PAGES}/Index.tsx`, 'ui-deadlines-index', alias);
const { default: ShowPage } = await bundle(`${PAGES}/Show.tsx`, 'ui-deadlines-show', alias);
const { default: CreatePage } = await bundle(`${PAGES}/Create.tsx`, 'ui-deadlines-create', alias);
const { runsOf, dateRange } = await bundle('resources/js/components/deadlines/calculation.ts', 'ui-deadlines-trail');

const step = (date, kind, description, legal_basis = null) => ({ date, kind, description, legal_basis });
const TRAIL = [
    step('2026-12-04', 'trigger', 'disponibilização no Diário da Justiça eletrônico'),
    step('2026-12-05', 'skipped', 'sábado — não é dia útil', 'Art. 216 CPC'),
    step('2026-12-06', 'skipped', 'domingo — não é dia útil', 'Art. 216 CPC'),
    step('2026-12-07', 'start_day', 'dia do começo do prazo — excluído da contagem', 'Art. 224, caput, CPC'),
    step('2026-12-08', 'skipped', 'feriado forense — Dia da Justiça — não contado', 'Lei 5.010/1966, Art. 62, IV'),
    step('2026-12-09', 'counted', '1º dia útil', 'Art. 219 CPC'),
    step('2026-12-10', 'counted', '2º dia útil', 'Art. 219 CPC'),
    step('2026-12-11', 'counted', '3º dia útil', 'Art. 219 CPC'),
    step('2026-12-14', 'counted', '4º dia útil (feriado municipal; conta no curso do prazo)', 'Art. 219 CPC'),
    step('2026-12-14', 'fatal', 'prazo fatal (vencimento)', 'Art. 224, caput, CPC'),
];
const CALCULATION = {
    fatal_date: '2026-12-14',
    soft_date: '2026-12-10',
    start_date: '2026-12-07',
    publication_date: '2026-12-07',
    effective_length: 4,
    trail: TRAIL,
    warnings: [{ code: 'local', message: 'Confira o calendário do tribunal.' }],
    rule_version: '2026-12-04.7',
};

const deadline = (id, urgency, extra = {}) => ({
    id,
    title: `Prazo ${id}`,
    kind: 'procedural',
    legal_case_id: 70 + id,
    case_title: 'Souza x Banco Azul',
    case_number: '0008123-89.2025.8.26.9999',
    assignee_name: 'Helena Duarte',
    soft_deadline: '2026-12-10',
    fatal_deadline: '2026-12-14',
    urgency,
    calculation: CALCULATION,
    workflow_status: 'assigned',
    ...extra,
});

const LIST = {
    firm: { id: 1, name: 'Souza Advogados' },
    deadlines: [deadline(1, 'overdue'), deadline(2, 'today'), deadline(3, 'upcoming'), deadline(4, 'later')],
    cases: [{ id: 71, title: 'Souza x Banco Azul', case_number: '0008123-89.2025.8.26.9999' }],
    members: [{ id: 5, name: 'Helena Duarte' }],
    filters: { assignee_id: null, legal_case_id: null, workflow_status: null },
    today: '2026-12-14',
    can_manage: true,
    reviews: [],
    publication_reviews: [],
};

function start(url) {
    installDom();
    setPage({ url, props: { auth: { user: { name: 'Ana' }, permissions: [] } } });
}

const calls = () => globalThis.__INERTIA_CALLS__;
const textOf = (element) => element?.textContent ?? '';
const press = (element) => act(() => element.click());
const buttonNamed = (root, name) =>
    [...root.querySelectorAll('button')].find((b) => (b.getAttribute('aria-label') ?? b.textContent) === name);
/** Presses a button of the question that is open. */
const answer = (name) => press(buttonNamed(document.querySelector('dialog[open]'), name));

/** Types into a field, or picks an option, as a person would. */
const choose = (field, value) =>
    act(() => {
        Reflect.set(Object.getPrototypeOf(field), 'value', value, field);
        field.dispatchEvent(new window.Event(field.tagName === 'SELECT' ? 'change' : 'input', { bubbles: true }));
    });

/** The page without the shell around it. */
async function render(url, element) {
    start(url);
    const { container } = await mount(element);
    return container.querySelector('main');
}

const renderList = (overrides = {}) => render('/erp/juridico/prazos', h(IndexPage, { ...LIST, ...overrides }));

await test('the trail gathers repeated days without losing a word or a day', () => {
    const runs = runsOf(TRAIL).map(({ from, to, text }) => `${dateRange(from, to)}: ${text}`);
    assert.deepEqual(runs, [
        '04/12/2026: disponibilização no Diário da Justiça eletrônico',
        '05/12 a 06/12/2026: sábado e domingo — não é dia útil',
        '07/12/2026: dia do começo do prazo — excluído da contagem',
        '08/12/2026: feriado forense — Dia da Justiça — não contado',
        '09/12 a 11/12/2026: 1º ao 3º dia útil',
        '14/12/2026: 4º dia útil (feriado municipal; conta no curso do prazo)',
        '14/12/2026: prazo fatal (vencimento)',
    ]);
    assert.equal(dateRange('2026-12-31', '2027-01-02'), '31/12/2026 a 02/01/2027');
});

await test('days with different articles of law never share a line', () => {
    const runs = runsOf([
        step('2026-12-06', 'skipped', 'domingo — não contado', 'Art. 216 CPC'),
        step('2026-12-07', 'skipped', 'ponto facultativo — não contado', 'Portaria 12/2026'),
    ]);
    assert.deepEqual(
        runs.map(({ basis }) => basis),
        ['Art. 216 CPC', 'Portaria 12/2026'],
    );
});

await test('the list counts and groups deadlines by the urgency the server gave them', async () => {
    const page = await renderList();
    const headings = [...page.querySelectorAll('h2')].map((heading) => textOf(heading));
    assert.deepEqual(headings, ['Vencidos 1', 'Hoje e próximos 5 dias úteis 2', 'Depois 1']);
    const status = textOf(page.querySelector('header [role="status"]'));
    assert.equal(status, '4 em aberto, 1 vencido, 1 vence hoje, 1 nos próximos 5 dias úteis');
    assert.equal(page.querySelectorAll('a[href="/erp/juridico/prazos/novo"]').length, 1);
});

await test('a row opens its calculation under itself and closes it again', async () => {
    const page = await renderList({ deadlines: [deadline(1, 'overdue'), deadline(4, 'later')] });
    const toggle = buttonNamed(page, 'Memória de cálculo: Prazo 1');
    assert.equal(toggle.getAttribute('aria-expanded'), 'false');
    assert.equal(page.querySelectorAll('ol').length, 0);

    await press(toggle);
    const room = document.getElementById(toggle.getAttribute('aria-controls'));
    assert.equal(toggle.getAttribute('aria-expanded'), 'true');
    assert.equal(room.closest('li') === toggle.closest('li'), true, 'the room is in its own row');
    assert.equal(room.querySelectorAll('ol > li').length, 7);
    assert.match(textOf(room), /Confira o calendário do tribunal\./);
    assert.match(textOf(room), /versão das regras 2026-12-04\.7/);

    await press(toggle);
    assert.equal(toggle.getAttribute('aria-expanded'), 'false');
    assert.equal(page.querySelectorAll('ol').length, 0);
});

await test('filters keep their names and address', async () => {
    const page = await renderList();
    const select = page.querySelector('select[name="workflow_status"]');
    await choose(select, 'filed');
    assert.deepEqual(calls(), [['get', '/erp/juridico/prazos', { workflow_status: 'filed' }]]);
    assert.equal(select.querySelectorAll('option[value="completed"]').length, 0);
});

await test('an empty list says why and offers the next step', async () => {
    let page = await renderList({ deadlines: [] });
    assert.match(textOf(page), /Nenhum prazo em aberto\./);
    assert.equal(page.querySelectorAll('a[href="/erp/juridico/prazos/novo"]').length, 2);

    page = await renderList({ deadlines: [], filters: { ...LIST.filters, assignee_id: 5 } });
    await press([...page.querySelectorAll('main button, button')].find((b) => b.textContent === 'Limpar filtros'));
    assert.deepEqual(calls(), [['get', '/erp/juridico/prazos', {}]]);
});

const REVIEW = {
    id: 31,
    deadline_id: 1,
    deadline_title: 'Prazo 1',
    case_label: '0008123-89.2025.8.26.9999',
    previous_fatal_deadline: '2026-12-16',
    proposed_fatal_deadline: '2026-12-14',
    previous_soft_deadline: '2026-12-14',
    proposed_soft_deadline: '2026-12-10',
    reason: 'Expediente normal em 15/12/2026.',
    calculation: null,
};

await test('a proposed date asks before it is accepted or dismissed', async () => {
    const page = await renderList({ reviews: [REVIEW] });
    assert.match(textOf(page), /antecipa o prazo/);
    await press(buttonNamed(page, 'Aceitar novo prazo'));
    assert.match(textOf(document.querySelector('dialog[open]')), /passa de 16\/12\/2026 para 14\/12\/2026/);
    await answer('Cancelar');
    assert.equal(calls().length, 0, 'nothing is sent without a yes');

    await press(buttonNamed(page, 'Aceitar novo prazo'));
    await answer('Aceitar novo prazo');
    await press(buttonNamed(page, 'Manter prazo atual'));
    await answer('Manter prazo atual');
    assert.deepEqual(calls(), [
        ['post', '/erp/juridico/prazos/revisoes/31/aceite', {}],
        ['post', '/erp/juridico/prazos/revisoes/31/descarte', {}],
    ]);

    const reader = await renderList({ reviews: [REVIEW], can_manage: false });
    assert.equal(buttonNamed(reader, 'Aceitar novo prazo'), undefined);
});

const PROOF = {
    id: 9,
    protocol_number: 'SP-2026-77',
    filed_at: '2026-12-11T17:20:00Z',
    size: 250_000,
    mime: 'application/pdf',
    sha256: 'a'.repeat(64),
    review_status: null,
    reviewed_at: null,
    return_reason: null,
    uploaded_by_name: 'Helena Duarte',
    reviewed_by_name: null,
    download_url: '/erp/juridico/prazos/1/comprovantes/9',
    after_fatal_deadline: false,
};
const NOTHING_ALLOWED = { assign: false, start: false, file: false, check: false, is_filer: false };

/** One deadline at a step, seen by someone who may do `allowed`. */
function renderShow(workflow_status, allowed = {}, { proofs = [], ...extra } = {}) {
    const props = {
        firm: LIST.firm,
        deadline: { ...deadline(1, 'later'), assignee_id: 5, cancelled_on: null, workflow_status, ...extra },
        proofs,
        assignable: [
            { id: 5, name: 'Helena Duarte' },
            { id: 6, name: 'Rafael Moura' },
        ],
        abilities: { ...NOTHING_ALLOWED, ...allowed },
        today: LIST.today,
        warning: null,
        max_proof_kilobytes: 5120,
    };
    return render('/erp/juridico/prazos/1', h(ShowPage, props));
}

const currentStep = (page) => textOf(page.querySelector('[aria-current="step"]'));

await test('a deadline names its own next step, only to who may take it', async () => {
    const steps = [
        ['triage', 'assign', 'Atribuir responsável', '1Etapa atual: Em triagem'],
        ['assigned', 'start', 'Iniciar trabalho', '2Etapa atual: Atribuído'],
        ['in_progress', 'file', 'Registrar protocolo', '3Etapa atual: Em andamento'],
        ['filed', 'check', 'Conferir protocolo', '4Etapa atual: Protocolado'],
    ];
    for (const [status, ability, label, current] of steps) {
        const page = await renderShow(status, { [ability]: true });
        assert.equal(textOf(page.querySelector('h1')), 'Prazo 1');
        assert.equal(currentStep(page), current);
        assert.equal(Boolean(buttonNamed(page, label)), true, label);
        const reader = await renderShow(status);
        assert.equal(Boolean(buttonNamed(reader, label)), false, `${label} without permission`);
    }
    const done = await renderShow('completed', {}, { proofs: [{ ...PROOF, review_status: 'approved' }] });
    assert.equal(currentStep(done), '5Etapa atual: Cumprido');
    assert.equal(done.querySelectorAll('header button').length, 0);
});

await test('starting the work is one press; assigning unfolds beside the name', async () => {
    let page = await renderShow('assigned', { start: true });
    await press(buttonNamed(page, 'Iniciar trabalho'));
    assert.deepEqual(calls(), [['post', '/erp/juridico/prazos/1/inicio', {}]]);

    page = await renderShow('triage', { assign: true }, { assignee_id: null, assignee_name: null });
    assert.equal(page.querySelectorAll('#assignee_id').length, 0);
    await press(buttonNamed(page, 'Atribuir responsável'));
    const options = [...page.querySelectorAll('#assignee_id option')].map((option) => textOf(option));
    assert.deepEqual(options, ['Selecione…', 'Helena Duarte', 'Rafael Moura']);
    await press(buttonNamed(page, 'Salvar responsável'));
    assert.deepEqual(calls(), [['post', '/erp/juridico/prazos/1/atribuicao', { assignee_id: '' }]]);
});

const openDialog = () => document.querySelector('dialog[open]');

await test('filing, checking and returning a protocol are forms that open from their buttons', async () => {
    let page = await renderShow('in_progress', { file: true });
    assert.equal(openDialog() === null, true);
    await press(buttonNamed(page, 'Registrar protocolo'));
    await answer('Registrar protocolo');
    const empty = { proof: null, protocol_number: '', filed_at: '' };
    assert.deepEqual(calls(), [['post', '/erp/juridico/prazos/1/protocolo', empty]]);
    assert.equal(openDialog() === null, true, 'the form closes once it is saved');

    page = await renderShow('filed', { check: true }, { proofs: [PROOF] });
    await press(buttonNamed(page, 'Conferir protocolo'));
    assert.match(textOf(openDialog()), /Protocolo SP-2026-77/);
    await answer('Marcar como cumprido');
    await press(buttonNamed(page, 'Devolver para correção'));
    await answer('Devolver protocolo');
    assert.deepEqual(calls(), [
        ['post', '/erp/juridico/prazos/1/conclusao', { proof_matches: false }],
        ['post', '/erp/juridico/prazos/1/devolucao', { reason: '' }],
    ]);
});

await test('who filed is told that someone else checks, and a cancelled deadline says so', async () => {
    const filer = await renderShow('filed', { is_filer: true }, { proofs: [PROOF] });
    assert.match(textOf(filer), /deve ser feita por outra pessoa/);
    const cancelled = await renderShow('assigned', {}, { cancelled_on: '2026-12-12' });
    assert.match(textOf(cancelled), /Prazo cancelado em 12\/12\/2026/);
    assert.equal(textOf(cancelled.querySelector('header')).includes('Cancelado'), true);
});

const NEW = {
    firm: LIST.firm,
    cases: [{ id: 71, title: 'Souza x Banco Azul', case_number: '0008123-89.2025.8.26.9999', court_ref: '8.26' }],
    members: LIST.members,
    courts: [
        { court_id: 1, court_unit_id: null, code: '8.26', label: 'TJSP — 8.26' },
        { court_id: 4, court_unit_id: null, code: '1.00', label: 'STF — 1.00' },
    ],
};

/** The form, with a deadline engine that answers only when told to. */
async function renderCreate() {
    const page = await render('/erp/juridico/prazos/novo', h(CreatePage, NEW));
    const asked = [];
    globalThis.fetch = (url, { signal }) =>
        new Promise((resolve, reject) => {
            const answer = (body) => act(async () => resolve({ ok: true, json: async () => body }));
            asked.push({ url: new URL(url, 'http://erp.test'), signal, answer, fail: () => act(async () => reject()) });
        });
    return { page, asked, dates: page.querySelector('[aria-live="polite"]') };
}

/** Longer than the pause the form makes while someone types. */
const pause = () => act(() => new Promise((resolve) => setTimeout(resolve, 340)));
const result = (fatal_date) => ({ ready: true, calculation: { ...CALCULATION, fatal_date } });
const isOld = (dates) => dates.getAttribute('aria-busy') === 'true';

await test('the preview keeps its old result, marked as old, while the next one loads', async () => {
    const { page, asked, dates } = await renderCreate();
    assert.match(textOf(dates), /Informe a data do marco inicial\./);
    await pause();
    assert.equal(asked.length, 0, 'nothing is asked while a date is missing');

    await choose(page.querySelector('#trigger_date'), '2026-12-04');
    await pause();
    assert.equal(asked[0].url.searchParams.get('trigger_date'), '2026-12-04');
    await asked[0].answer(result('2026-12-14'));
    assert.match(textOf(dates), /14\/12\/2026/);
    assert.equal(isOld(dates), false);

    await choose(page.querySelector('#length'), '10');
    assert.match(textOf(dates), /14\/12\/2026/, 'the old result stays');
    assert.equal(isOld(dates), true, 'and is marked at once, before the request leaves');
    await pause();
    await choose(page.querySelector('#length'), '12');
    assert.equal(asked[1].signal.aborted, true, 'an outdated request is dropped');
    await pause();
    await asked[2].answer(result('2027-01-28'));
    assert.match(textOf(dates), /28\/01\/2027/);
    assert.equal(isOld(dates), false);
});

await test('a fatal date never outlives what it was counted from', async () => {
    const { page, asked, dates } = await renderCreate();
    await choose(page.querySelector('#trigger_date'), '2026-12-04');
    await pause();
    await asked[0].answer(result('2026-12-14'));

    await choose(page.querySelector('#length'), '20');
    await pause();
    await asked[1].fail();
    assert.equal(textOf(dates).includes('14/12/2026'), false, 'no date after a failed request');
    assert.match(textOf(page), /Não foi possível calcular a prévia\./);

    await choose(page.querySelector('#trigger_date'), '');
    assert.match(textOf(dates), /Informe a data do marco inicial\./);
    assert.equal(textOf(page).includes('Não foi possível calcular'), false);
});

await test('rare fields stay folded until someone asks or they matter', async () => {
    const { page } = await renderCreate();
    assert.equal(page.querySelector('#court_ref') === null, true);
    await press(buttonNamed(page, 'Mais opçõestribunal, prazo em dobro, portal'));
    assert.match(textOf(page), /Sem escolha, vale o do processo: TJSP — 8\.26\./);
    await choose(page.querySelector('#court_ref'), '1.00');
    assert.match(textOf(page.querySelector('#stf-note')), /Res\. STF 700\/2020/);
    assert.equal(page.querySelector('#trigger_kind').value, 'publication');
    assert.equal(page.querySelector('#alternate_trigger_kind') === null, true, 'no portal without the prerogative');

    await press(buttonNamed(page, 'Material'));
    assert.equal(page.querySelector('#doubled_reason') === null, true, 'substantive time is never doubled');
    assert.equal(page.querySelectorAll('input[name="substantive_nature"]').length, 2);
    assert.equal(page.querySelector('#unit').value, 'days');
});
