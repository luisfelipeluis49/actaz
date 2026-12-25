// What changes in the deadline forms when the kind of count or the case changes (#519). A date that keeps its value under
// another trigger, or an answer that stays from another case, gives a fatal date that is too late.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { act, installDom, mount } from './support/dom.mjs';
import { setPage } from './support/inertia-stub.mjs';

installDom();
const React = await import('react');
const h = React.createElement;
const alias = { '@inertiajs/react': 'tests/support/inertia-visits-stub.mjs' };
const DEADLINES = 'resources/js/components/deadlines';
const { initialCreateData, portalTriggers, withCase, withFormKind } = await bundle(
    `${DEADLINES}/create/options.ts`,
    'ui-crim-options',
);
const { presetsFor } = await bundle(`${DEADLINES}/create/presets.ts`, 'ui-crim-presets');
const { CivilWithoutArea } = await bundle(`${DEADLINES}/CivilWithoutArea.tsx`, 'ui-crim-area', alias);
const { CivilInCriminal } = await bundle(`${DEADLINES}/CivilInCriminal.tsx`, 'ui-crim-list', alias);
const { PublicationDeadlineForm } = await bundle(
    'resources/js/components/publications/PublicationDeadlineForm.tsx',
    'ui-crim-publication',
    alias,
);

const typed = (extra) => ({ ...initialCreateData(7), trigger_date: '2027-03-01', ...extra });
const start = ({ trigger_kind, trigger_date }) => [trigger_kind, trigger_date];

async function show(element) {
    installDom();
    setPage({ url: '/erp/juridico/prazos', props: { auth: { user: { name: 'Ana' }, permissions: [] }, errors: {} } });
    const { container } = await mount(element);
    return container;
}

const calls = () => globalThis.__INERTIA_CALLS__;
const hrefs = (root) => [...root.querySelectorAll('a')].map((link) => link.getAttribute('href'));

await test('the date of a citation never becomes the date of the gazette', () => {
    // Citation on Mon 01/03/2027, ten days: 11/03. Read as the gazette it would be 12/03.
    const citation = typed({ trigger_kind: 'electronic_citation_confirmed' });
    assert.deepEqual(start(withFormKind(citation, 'criminal')), ['manual', '2027-03-01']);
    for (const known of ['publication', 'availability', 'intimation', 'tacit_electronic', 'manual']) {
        assert.deepEqual(start(withFormKind(typed({ trigger_kind: known }), 'criminal')), [known, '2027-03-01']);
    }
    // A trigger that the other kind does not know takes its date away with it.
    assert.deepEqual(start(withFormKind(typed({ trigger_kind: 'unheard_of' }), 'criminal')), ['', '']);
});

/** Next to the gazette. Sat 06/03/2027, five days: 12/03, and 15/03 if it were an intimation read in a portal. */
await test('a citation as the second date stays the day of the notice', () => {
    const second = (form) => [form.alternate_trigger_kind, form.alternate_trigger_date];
    const citation = { alternate_trigger_kind: 'electronic_citation_confirmed', alternate_trigger_date: '2027-03-06' };
    const criminal = withFormKind(typed(citation), 'criminal');
    assert.deepEqual(second(criminal), ['manual', '2027-03-06']);
    assert.equal(portalTriggers('criminal').filter(({ value }) => value === 'manual').length, 1);
    // A civil deadline has no such second date. The day stays, so nothing is saved until somebody says what it is.
    assert.deepEqual(second(withFormKind(criminal, 'procedural')), ['', '2027-03-06']);
});

await test('the answers about one case do not go to another', () => {
    const answers = { recess_rule: 'suspended', case_place: '8.26/12', court_ref: '8.26', doubled_reason: 'spouses' };
    const other = withCase(typed({ ...answers, personal_intimation: true }), '8');
    assert.deepEqual(
        [other.recess_rule, other.case_place, other.court_ref, other.doubled_reason, other.personal_intimation],
        ['', '', '', '', false],
    );
    assert.equal(other.trigger_date, '2027-03-01');
});

await test('the templates say where the count starts and what the small claims court changes', () => {
    const [answer, appeal] = presetsFor('criminal', '8.26');
    assert.deepEqual([answer.value, answer.trigger], ['resposta_acusacao', 'manual']);
    assert.match(answer.hint, /data da citação/);
    assert.match(appeal.hint, /8 dias, ou 3 em contravenção penal \(art\. 600 CPP\)/);
    const civil = presetsFor('procedural', '8.26');
    assert.match(civil.find(({ value }) => value === 'apelacao').hint, /10 dias úteis .*arts\. 12-A e 42/);
});

const row = (id) => ({
    id,
    legal_case_id: 40 + id,
    title: `Prazo ${id}`,
    case_label: `Processo ${id}`,
    fatal_deadline: '2027-02-17',
});

await test('civil counts in cases without an area say so, and lead to the case', async () => {
    const nearest = [1, 2, 3, 4].map(row);
    const page = await show(h(CivilWithoutArea, { found: { total: 4, can_edit_cases: true, nearest } }));
    assert.match(page.textContent, /4 prazos estão em processos sem área de atuação/);
    assert.equal(hrefs(page).filter((href) => href.endsWith('/editar')).length, 3);
    await act(() => page.querySelector('button').click());
    assert.equal(hrefs(page).includes('/erp/juridico/cases/44/editar'), true);

    const reader = await show(h(CivilWithoutArea, { found: { total: 1, can_edit_cases: false, nearest: [row(1)] } }));
    assert.deepEqual(hrefs(reader), ['/erp/juridico/prazos/1']);
    const none = await show(h(CivilWithoutArea, { found: { total: 0, can_edit_cases: true, nearest: [] } }));
    assert.equal(none.textContent, '');
});

await test('who may not correct a deadline gets no link to the correction', async () => {
    const deadlines = [row(9)];
    const page = await show(h(CivilInCriminal, { deadlines, canCorrect: false }));
    assert.deepEqual(hrefs(page), ['/erp/juridico/prazos/9']);
    assert.match(page.textContent, /avise quem cuida/);
});

const UNITS = [{ court_id: 1, court_unit_id: 12, code: '8.26/12', label: 'TJSP — Comarca de Santos — 8.26/12' }];

async function publicationForm(court) {
    const props = {
        action: '/erp/juridico/publicacoes/3/prazos',
        publication: { id: 3, communication_type: 'Intimação', availability_date: '2027-01-20' },
        legalCase: { id: 7, title: 'Ação penal', criminal: true },
        suggestedUserId: null,
        court: { court: '8.26', units: UNITS, suggested: { code: '8.26/12', organ: null }, asks_place: true, ...court },
    };
    globalThis.fetch = async (request) => {
        const people = (request.url ?? request).includes('/responsaveis');
        return { ok: true, json: async () => (people ? { eligible: [], addable: [] } : { ready: false }) };
    };
    return show(h(PublicationDeadlineForm, props));
}

await test('a comarca chosen on a publication stays on the case only when the person ticks the box', async () => {
    const submit = (page) => act(() => page.querySelector('form').requestSubmit());
    const page = await publicationForm({});
    const box = page.querySelector('#remember_place');
    assert.equal(box.checked, false);
    await submit(page);
    assert.equal(calls().at(-1)[2].remember_place, false);
    await act(() => box.click());
    await submit(page);
    assert.deepEqual([calls().at(-1)[2].remember_place, calls().at(-1)[2].court_ref], [true, '8.26/12']);

    const known = await publicationForm({ asks_place: false });
    assert.equal(known.querySelector('#remember_place') === null, true);
});
