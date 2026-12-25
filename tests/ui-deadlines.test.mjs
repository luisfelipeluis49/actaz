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
const { default: CorrectPage } = await bundle(`${PAGES}/Correct.tsx`, 'ui-deadlines-correct', alias);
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
    needs_assignee: false,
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
    filters: { assignee_id: null, legal_case_id: null, workflow_status: null, needs_assignee: null },
    today: '2026-12-14',
    can_manage: true,
    needs_assignee: { total: 0, nearest: [] },
    civil_in_criminal: [],
    civil_without_area: { total: 0, can_edit_cases: true, nearest: [] },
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
    awaits_check: false,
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
const NOTHING_ALLOWED = { assign: false, start: false, file: false, check: false, change: false, is_filer: false };
const HELENA = { id: 5, name: 'Helena Duarte' };
const RAFAEL = { id: 6, name: 'Rafael Moura' };
const BASES = [
    { value: 'judge_extension', label: 'Prazo ampliado pelo juiz', legal_basis: 'Art. 139, VI, CPC' },
    { value: 'other', label: 'Outro', legal_basis: 'Fundamento no motivo da alteração' },
];

/** One deadline at a step, seen by someone who may do `allowed`. */
function renderShow(
    workflow_status,
    allowed = {},
    { proofs = [], changes = [], pending = [], addable = [], ...extra } = {},
) {
    const props = {
        firm: LIST.firm,
        deadline: {
            ...deadline(1, 'later'),
            assignee_id: 5,
            soft_offset_days: 2,
            revision: 'rev-1',
            cancelled_on: null,
            workflow_status,
            ...extra,
        },
        proofs,
        changes,
        pending,
        hand_bases: BASES,
        assignable: { eligible: [HELENA, RAFAEL], addable },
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
    assert.deepEqual(calls(), [['post', '/erp/juridico/prazos/1/atribuicao', { assignee_id: '', add_to_team: false }]]);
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
        ['post', '/erp/juridico/prazos/1/conclusao', { proof_matches: false, proof_id: PROOF.id }],
        ['post', '/erp/juridico/prazos/1/devolucao', { reason: '', proof_id: PROOF.id }],
    ]);
});

await test('an open question about the date is on the page and in the check', async () => {
    const pending = [
        { kind: 'publication_changed', fatal_deadline: null, href: '/erp/juridico/prazos/revisoes-publicacao/7' },
        { kind: 'calendar_proposal', fatal_deadline: '2026-12-15', href: '/erp/juridico/prazos' },
        { kind: 'portal_date', fatal_deadline: '2026-12-11', href: null },
    ];
    const page = await renderShow('filed', { check: true }, { proofs: [PROOF], pending });
    assert.equal(textOf(page).split('Falta uma decisão sobre a data deste prazo').length, 2);
    await press(buttonNamed(page, 'Conferir protocolo'));
    const dialog = textOf(openDialog());
    assert.match(dialog, /Falta uma decisão sobre a data deste prazo/);
    assert.match(dialog, /publicação que gerou este prazo foi alterada/);
    assert.match(dialog, /novo prazo fatal é 15\/12\/2026/);
    assert.match(dialog, /ciência no portal\. Contado também por ela, o prazo fatal seria 11\/12\/2026/);
    assert.match(dialog, /em vigor: 14\/12\/2026\. Depois da conferência a data não muda mais/);
    assert.equal(openDialog().querySelectorAll('a[href="/erp/juridico/prazos/revisoes-publicacao/7"]').length, 1);

    const clear = await renderShow('filed', { check: true }, { proofs: [PROOF] });
    assert.equal(textOf(clear).includes('Falta uma decisão'), false);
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
    selected_case_id: 71,
    courts: [
        { court_id: 1, court_unit_id: null, code: '8.26', label: 'TJSP — 8.26' },
        { court_id: 4, court_unit_id: null, code: '1.00', label: 'STF — 1.00' },
    ],
};

/** The form, with a deadline engine that answers only when told to. */
async function renderCreate(overrides = {}, element = h(CreatePage, { ...NEW, ...overrides })) {
    const [asked, people] = [[], []];
    globalThis.fetch = (url, { signal }) =>
        new Promise((resolve, reject) => {
            const answer = (body) => act(async () => resolve({ ok: true, json: async () => body }));
            const request = {
                url: new URL(url, 'http://erp.test'),
                signal,
                answer,
                fail: () => act(async () => reject()),
            };
            (request.url.pathname.endsWith('/responsaveis') ? people : asked).push(request);
        });
    const page = await render('/erp/juridico/prazos/novo', element);
    return { page, asked, people, dates: page.querySelector('[aria-live="polite"]') };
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

const TWO_CASES = [...NEW.cases, { id: 72, title: 'Lima x Porto', case_number: null, court_ref: null }];

await test('the case is the one the form came from; from anywhere else the person chooses', async () => {
    const fromCase = await renderCreate({ cases: TWO_CASES, selected_case_id: 72 });
    assert.equal(fromCase.page.querySelector('#legal_case_id').value, '72');
    const { page, asked, people, dates } = await renderCreate({ cases: TWO_CASES, selected_case_id: null });
    assert.equal(page.querySelector('#legal_case_id').value, '');
    await choose(page.querySelector('#trigger_date'), '2026-12-04');
    await pause();
    assert.equal(asked.length + people.length, 0, 'nothing is counted for a case nobody chose');
    assert.match(textOf(dates), /Informe o processo\./);
    assert.equal(page.querySelector('#assignee_id').disabled, true);
});

await test('only people of the chosen case are offered, and an outsider can join its team', async () => {
    const { page, people } = await renderCreate({ cases: TWO_CASES });
    const select = page.querySelector('#assignee_id');
    assert.equal(people[0].url.search, '?legal_case_id=71&purpose=deadline');
    await people[0].answer({ eligible: [HELENA], addable: [RAFAEL] });
    assert.deepEqual(
        [...select.querySelectorAll('option')].map((option) => textOf(option)),
        ['Sem responsável', 'Helena Duarte', 'Rafael Moura'],
    );
    assert.equal(page.querySelector('#assignee_id-add_to_team') === null, true);
    await choose(select, '6');
    await press(page.querySelector('#assignee_id-add_to_team'));
    await act(() => page.querySelector('form').requestSubmit());
    const [, , sent] = calls()[0];
    assert.deepEqual([sent.assignee_id, sent.add_to_team, sent.legal_case_id], [6, true, 71]);

    await choose(page.querySelector('#legal_case_id'), '72');
    assert.equal(select.disabled, true, 'nobody is offered until the other case has answered');
    await people[1].answer({ eligible: [HELENA], addable: [] });
    assert.equal(select.value, '', 'the choice belonged to the other case');
});

await test('when the people cannot be loaded the form says so and tries again', async () => {
    const { page, people } = await renderCreate();
    await people[0].fail();
    assert.match(textOf(page.querySelector('[role="alert"]')), /Não foi possível carregar as pessoas/);
    await press(buttonNamed(page, 'Tentar de novo'));
    await people[1].answer({ eligible: [HELENA], addable: [] });
    assert.equal(page.querySelector('#assignee_id').disabled, false);
});

const CHANGE = {
    id: 3,
    kind: 'corrected',
    changed_at: '2026-12-10T12:00:00Z',
    changed_by_name: 'Rafael Moura',
    reason: 'Data lida errada na certidão.',
    previous_fatal_deadline: '2026-12-16',
    fatal_deadline: '2026-12-14',
    previous_soft_deadline: '2026-12-14',
    soft_deadline: '2026-12-10',
};

await test('the history shows old and new date, who and why, also to who double-checks', async () => {
    const page = await renderShow('filed', { check: true }, { proofs: [PROOF], changes: [CHANGE] });
    const history = /Prazo corrigido.*Rafael Moura.*16\/12\/2026 → 14\/12\/2026.*Motivo: Data lida errada/;
    assert.match(textOf(page), history);
    await press(buttonNamed(page, 'Conferir protocolo'));
    assert.match(textOf(openDialog()), history);
    const untouched = await renderShow('assigned');
    assert.equal(textOf(untouched).includes('Histórico de alterações'), false);
});

const chooseItem = async (page, label) => {
    await press(buttonNamed(page, 'Alterar'));
    const item = [...document.querySelectorAll('[role="menuitem"]')].find((entry) => textOf(entry) === label);
    await press(item);
};

await test('a date by hand and a cancellation send the reason and the revision on the screen', async () => {
    let page = await renderShow('assigned', { change: true });
    await chooseItem(page, 'Alterar data por decisão…');
    await choose(openDialog().querySelector('#fatal_deadline'), '2027-02-10');
    await choose(openDialog().querySelector('#basis'), 'judge_extension');
    await choose(openDialog().querySelector('#reason'), 'Decisão de 11/12.');
    await answer('Alterar data');
    const sent = {
        fatal_deadline: '2027-02-10',
        basis: 'judge_extension',
        soft_offset_days: 2,
        reason: 'Decisão de 11/12.',
        seen_revision: 'rev-1',
    };
    assert.deepEqual(calls(), [['put', '/erp/juridico/prazos/1/data', sent]]);

    page = await renderShow('assigned', { change: true });
    await chooseItem(page, 'Cancelar prazo…');
    await choose(openDialog().querySelector('#reason'), 'Processo errado.');
    await answer('Cancelar prazo');
    const cancelled = { reason: 'Processo errado.', seen_revision: 'rev-1' };
    assert.deepEqual(calls(), [['post', '/erp/juridico/prazos/1/cancelamento', cancelled]]);
    const reader = await renderShow('filed');
    assert.equal(buttonNamed(reader, 'Alterar'), undefined);
});

const CORRECT = {
    firm: LIST.firm,
    current: {
        id: 1,
        fatal_deadline: '2026-12-16',
        soft_deadline: '2026-12-14',
        set_by_hand: true,
        revision: 'rev-1',
    },
    refusal: null,
    criminal_count: false,
    facts: {
        title: 'Réplica',
        kind: 'procedural',
        trigger_kind: 'backward_from_event',
        trigger_date: '2026-12-04',
        length: 10,
        unit: 'business_days',
        doubled_reason: null,
        substantive_nature: null,
        recess_rule: null,
        court_ref: null,
        soft_offset_days: 1,
        alternate_trigger_kind: null,
        alternate_trigger_date: null,
        personal_intimation: false,
    },
    courts: NEW.courts,
    legal_case: NEW.cases[0],
};

await test('a correction starts from the stored facts and saves only the date on the screen', async () => {
    const { page, asked } = await renderCreate({}, h(CorrectPage, CORRECT));
    assert.equal(page.querySelector('#trigger_kind').value, 'backward_from_event');
    assert.equal(page.querySelector('#length').value, '10');
    assert.match(textOf(page), /Prazo fatal em vigor: 16\/12\/2026.*informada manualmente/);
    await pause();
    const submit = () => act(() => page.querySelector('form').requestSubmit());
    await submit();
    assert.equal(calls()[0][2].confirmed_fatal_deadline, null, 'no date is confirmed before it is shown');
    await asked[0].answer(result('2026-12-14'));
    assert.match(textOf(page), /Ao salvar, passa para 14\/12\/2026/);
    await submit();
    const [method, url, sent] = calls()[1];
    assert.deepEqual([method, url], ['put', '/erp/juridico/prazos/1/correcao']);
    assert.deepEqual(
        [sent.seen_revision, sent.confirmed_fatal_deadline, sent.legal_case_id, sent.soft_offset_days],
        ['rev-1', '2026-12-14', 71, 1],
    );
    const filed = await renderCreate({}, h(CorrectPage, { ...CORRECT, refusal: 'Este prazo já foi protocolado.' }));
    assert.equal(filed.page.querySelector('form') === null, true);
});

await test('deadlines without a person who can do the work are named first', async () => {
    const waiting = { id: 4, title: 'Prazo 4', case_label: 'Souza x Banco Azul', fatal_deadline: '2026-12-14' };
    const page = await renderList({
        needs_assignee: { total: 1, nearest: [waiting] },
        deadlines: [deadline(4, 'later', { needs_assignee: true })],
    });
    assert.match(textOf(page), /1 prazo precisa de responsável/);
    assert.equal(page.querySelectorAll('a[href="/erp/juridico/prazos/4"]').length, 2);
    const shown = await renderShow('assigned', { assign: true }, { needs_assignee: true });
    await press(buttonNamed(shown, 'Trocar'));
    assert.equal(shown.querySelector('#assignee_id').value, '', 'nobody is chosen yet');
});

const CRIMINAL_CASE = { id: 73, title: 'Ação penal', case_number: null, court_ref: null, criminal: true };
const pressed = (page) => textOf(page.querySelector('[aria-label="Tipo de prazo"] [aria-pressed="true"]'));

await test('a criminal case starts with the criminal count and offers nothing of the civil one', async () => {
    const { page } = await renderCreate({ cases: [...TWO_CASES, CRIMINAL_CASE], selected_case_id: 73 });
    assert.equal(pressed(page), 'Processual penal');
    assert.equal(page.querySelector('#unit').value, 'days');
    assert.equal(page.querySelector('#length').value, '', 'no usual length: 15 days would be too late');
    const values = (id) => [...page.querySelector(id).options].map((option) => option.value);
    assert.equal(values('#trigger_kind').includes('electronic_citation_confirmed'), false);
    assert.deepEqual(values('#preset'), ['', 'resposta_acusacao', 'apelacao_penal', 'embargos_declaracao_penal']);
    await press(buttonNamed(page, 'Mais opçõestribunal, prazo em dobro, portal'));
    assert.deepEqual(values('#doubled_reason'), ['', 'public_defender']);

    await choose(page.querySelector('#preset'), 'apelacao_penal');
    assert.equal(page.querySelector('#length').value, '5');
    assert.equal(page.querySelector('#title').value, 'Apelação');
    assert.match(textOf(page), /art\. 600 CPP/);
});

await test('the kind follows the area of the case until the person chooses it', async () => {
    const { page } = await renderCreate({ cases: [...TWO_CASES, CRIMINAL_CASE], selected_case_id: null });
    assert.equal(pressed(page), 'Processual');
    await choose(page.querySelector('#legal_case_id'), '73');
    assert.equal(pressed(page), 'Processual penal');
    await choose(page.querySelector('#legal_case_id'), '72');
    assert.equal(pressed(page), 'Processual');
    assert.equal(page.querySelector('#length').value, '15');
    await press(buttonNamed(page, 'Processual'));
    await choose(page.querySelector('#legal_case_id'), '73');
    assert.equal(pressed(page), 'Processual', 'the server warns about it, the form does not undo a choice');
});

await test('the question about the suspension comes when the count meets it, and its answer is sent', async () => {
    const { page, asked } = await renderCreate({ cases: [CRIMINAL_CASE], selected_case_id: 73 });
    await choose(page.querySelector('#length'), '10');
    await choose(page.querySelector('#trigger_date'), '2026-12-14');
    await pause();
    assert.equal(page.querySelector('#recess_rule') === null, true);
    const unanswered = { code: 'criminal_recess_unanswered', message: 'Falta dizer se há exceção.' };
    await asked[0].answer({
        ready: true,
        calculation: { ...CALCULATION, fatal_date: '2026-12-28', warnings: [unanswered] },
    });
    await choose(page.querySelector('#recess_rule'), 'custody');
    await pause();
    assert.equal(asked[1].url.searchParams.get('recess_rule'), 'custody');
    await act(() => page.querySelector('form').requestSubmit());
    const [, , sent] = calls()[0];
    assert.deepEqual([sent.kind, sent.unit, sent.recess_rule], ['criminal', 'days', 'custody']);
});

await test('civil counts in criminal cases are listed, and open with the criminal count and without a length', async () => {
    const row = { id: 9, title: 'Alegações', case_label: 'Ação penal', fatal_deadline: '2027-02-17' };
    const page = await renderList({ civil_in_criminal: [row] });
    assert.match(textOf(page), /prazo fatal 17\/02\/2027; confira a duração: no processo penal os prazos são outros/);
    assert.equal(page.querySelectorAll('a[href="/erp/juridico/prazos/9/correcao?contagem=penal"]').length, 1);

    const facts = { ...CORRECT.facts, trigger_kind: 'publication', length: 15, doubled_reason: 'public_treasury' };
    const props = { ...CORRECT, criminal_count: true, facts, legal_case: CRIMINAL_CASE };
    const corrected = await renderCreate({}, h(CorrectPage, props));
    assert.equal(pressed(corrected.page), 'Processual penal');
    assert.equal(
        corrected.page.querySelector('#length').value,
        '',
        'an appeal has 15 business days there, and 5 days here',
    );
    assert.equal(corrected.page.querySelector('#trigger_kind').value, 'publication');
});

await test('where the case runs is asked once, and the court of one deadline does not answer it', async () => {
    const places = [
        { court_id: 1, court_unit_id: null, code: '8.26', label: 'TJSP — 8.26' },
        { court_id: 1, court_unit_id: 12, code: '8.26/12', label: 'TJSP — Comarca de São Paulo — 8.26/12' },
        { court_id: 2, court_unit_id: 30, code: '5.02/30', label: 'TRT2 — Município de Osasco — 5.02/30' },
    ];
    const known = { ...NEW.cases[0], court_ref: '8.26/12', asks_place: false };
    const { page: silent } = await renderCreate({ cases: [known], courts: places });
    assert.equal(silent.querySelector('#case_place') === null, true);

    const asking = { ...NEW.cases[0], court_ref: '8.26', asks_place: true };
    const { page, asked } = await renderCreate({ cases: [asking], courts: places });
    const options = [...page.querySelector('#case_place').options].map((option) => option.value);
    assert.deepEqual(options, ['', '8.26/12', '8.26'], 'only places of its own court, and a way to say none');
    await choose(page.querySelector('#trigger_date'), '2027-01-22');
    await choose(page.querySelector('#case_place'), '8.26/12');
    await pause();
    assert.equal(asked[asked.length - 1].url.searchParams.get('case_place'), '8.26/12');
    await act(() => page.querySelector('form').requestSubmit());
    const [, , sent] = calls()[0];
    assert.deepEqual([sent.case_place, sent.court_ref], ['8.26/12', null]);

    await press(buttonNamed(page, 'Mais opçõestribunal, prazo em dobro, portal'));
    await choose(page.querySelector('#court_ref'), '5.02/30');
    assert.equal(page.querySelector('#case_place') === null, true);
});

await test('a confirmed electronic citation is on offer, at the Supremo only with the prerogative', async () => {
    const offered = (page) => [...page.querySelectorAll('#trigger_kind option')].map((option) => option.value);
    const { page } = await renderCreate();
    assert.equal(offered(page).includes('electronic_citation_confirmed'), true);
    await choose(page.querySelector('#trigger_kind'), 'electronic_citation_confirmed');
    await choose(page.querySelector('#trigger_date'), '2026-12-04');
    assert.equal(page.querySelector('#trigger_kind').value, 'electronic_citation_confirmed');

    await press(buttonNamed(page, 'Mais opçõestribunal, prazo em dobro, portal'));
    await choose(page.querySelector('#court_ref'), '1.00');
    assert.equal(offered(page).includes('electronic_citation_confirmed'), false);
    await press(page.querySelector('#personal_intimation'));
    assert.equal(offered(page).includes('electronic_citation_confirmed'), true);
});

const { correctionData } = await bundle('resources/js/components/deadlines/create/correction.ts', 'ui-deadlines-facts');

await test('a correction leaves a missing fact empty and guesses nothing', () => {
    const missing = {
        title: 'Prazo antigo',
        kind: 'procedural',
        trigger_kind: null,
        trigger_date: null,
        length: null,
        unit: null,
        doubled_reason: null,
        substantive_nature: null,
        court_ref: null,
        soft_offset_days: 0,
        alternate_trigger_kind: null,
        alternate_trigger_date: null,
        personal_intimation: false,
    };
    const { trigger_kind, trigger_date, length, unit, soft_offset_days } = correctionData(71, missing);
    assert.deepEqual(
        { trigger_kind, trigger_date, length, unit, soft_offset_days },
        { trigger_kind: '', trigger_date: '', length: '', unit: '', soft_offset_days: '0' },
    );
    const stored = { ...missing, trigger_kind: 'publication', trigger_date: '2026-12-07', length: 5, unit: 'days' };
    const kept = correctionData(71, stored);
    assert.deepEqual(
        [kept.trigger_kind, kept.trigger_date, kept.length, kept.unit],
        ['publication', '2026-12-07', '5', 'days'],
    );
});
