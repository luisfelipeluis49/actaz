// What a page may not do behind somebody's back (#519): an old form, a date set by hand, a filed deadline, a cut list.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { act, installDom, mount } from './support/dom.mjs';
import { setPage } from './support/inertia-stub.mjs';

installDom();
const React = await import('react');
const h = React.createElement;
const alias = { '@inertiajs/react': 'tests/support/inertia-visits-stub.mjs' };
const PARTS = 'resources/js/components/deadlines';
const { DecisionForm } = await bundle(`${PARTS}/review/DecisionForm.tsx`, 'ui-deadline-reviews-form', alias);
const { default: PendingReviews } = await bundle(`${PARTS}/PendingReviews.tsx`, 'ui-deadline-reviews-list', alias);
const { NeedsAssignee } = await bundle(`${PARTS}/NeedsAssignee.tsx`, 'ui-deadline-reviews-waiting', alias);
const { default: CorrectPage } = await bundle(
    'resources/js/pages/Erp/Law/Deadlines/Correct.tsx',
    'ui-deadline-reviews-correct',
    alias,
);

const calls = () => globalThis.__INERTIA_CALLS__;
const buttonNamed = (root, name) => [...root.querySelectorAll('button')].find((b) => b.textContent === name);

function show(element) {
    installDom();
    setPage({ url: '/erp/juridico/prazos', props: { auth: { user: { name: 'Ana' }, permissions: [] } } });
    globalThis.fetch = () => new Promise(() => {});
    return mount(element);
}

const DEADLINE = {
    id: 1,
    title: 'Réplica',
    kind: 'procedural',
    trigger_kind: 'availability',
    trigger_date: '2026-12-01',
    length: 15,
    unit: 'business_days',
    soft_deadline: '2027-02-25',
    fatal_deadline: '2027-03-01',
    assignee_name: null,
    is_open: true,
    completed: false,
    cancelled: false,
    can_recalculate: true,
    set_by_hand: false,
    awaits_check: false,
    court_ref: '8.26',
    calculation: null,
};

const decisionForm = (deadline) =>
    h(DecisionForm, {
        review: { id: 7 },
        deadline: { ...DEADLINE, ...deadline },
        suggestedTriggerDate: '2026-12-02',
        courtUnits: { court: '8.26', units: [] },
    });

const recalculate = (container) => act(() => container.querySelector('input[value="recalculate"]').click());

await test('a recalculation warns before it replaces a date set by hand', async () => {
    const { container } = await show(decisionForm({ set_by_hand: true }));
    assert.equal(container.textContent.includes('informada manualmente'), false, 'keeping replaces nothing');
    await recalculate(container);
    assert.match(container.textContent, /informada manualmente.*substituída pela data calculada/);

    const counted = await show(decisionForm({}));
    await recalculate(counted.container);
    assert.equal(counted.container.textContent.includes('informada manualmente'), false);
});

await test('a review of a filed deadline waits for the double check, and says so', async () => {
    const { container } = await show(decisionForm({ awaits_check: true }));
    assert.match(container.textContent, /espera a conferência/);
    assert.equal(container.querySelector('form') === null, true);

    const review = {
        id: 31,
        deadline_id: 1,
        deadline_title: 'Réplica',
        case_label: 'Souza x Banco Azul',
        previous_fatal_deadline: '2026-12-16',
        proposed_fatal_deadline: '2026-12-14',
        previous_soft_deadline: '2026-12-14',
        proposed_soft_deadline: '2026-12-10',
        reason: 'Expediente normal em 15/12/2026.',
        calculation: null,
        awaits_check: true,
    };
    const listed = await show(h(PendingReviews, { reviews: [review], canManage: true }));
    assert.match(listed.container.textContent, /espera a conferência/);
    assert.equal(buttonNamed(listed.container, 'Aceitar novo prazo'), undefined);
    assert.equal(buttonNamed(listed.container, 'Manter prazo atual'), undefined);
});

await test('a long list names the nearest deadlines and links to all of them', async () => {
    const nearest = [1, 2, 3, 4, 5].map((id) => ({
        id,
        title: `Prazo ${id}`,
        case_label: 'Souza x Banco Azul',
        fatal_deadline: '2026-12-14',
    }));
    const { container } = await show(h(NeedsAssignee, { waiting: { total: 23, nearest }, listed: false }));
    assert.match(container.textContent, /23 prazos precisam de responsável/);
    assert.equal(container.querySelectorAll('li').length, 5);
    const all = container.querySelector('a[href="/erp/juridico/prazos?needs_assignee=true"]');
    assert.equal(all.textContent, 'Ver os 23 prazos');

    const below = await show(h(NeedsAssignee, { waiting: { total: 23, nearest }, listed: true }));
    assert.equal(below.container.querySelectorAll('li, a').length, 0, 'the list below already shows them');
});

const correct = (revision, fatal_deadline) =>
    h(CorrectPage, {
        firm: { id: 1, name: 'Souza Advogados' },
        current: { id: 1, fatal_deadline, soft_deadline: '2026-12-14', set_by_hand: false, revision },
        refusal: null,
        facts: {
            title: 'Réplica',
            kind: 'procedural',
            trigger_kind: 'availability',
            trigger_date: '2026-12-04',
            length: 10,
            unit: 'business_days',
            doubled_reason: null,
            substantive_nature: null,
            court_ref: null,
            soft_offset_days: 1,
            alternate_trigger_kind: null,
            alternate_trigger_date: null,
            personal_intimation: false,
        },
        courts: [{ court_id: 1, court_unit_id: null, code: '8.26', label: 'TJSP — 8.26' }],
        legal_case: { id: 71, title: 'Souza x Banco Azul', case_number: null, court_ref: '8.26' },
    });

await test('a refused form stays an old form: the second press sends the same revision', async () => {
    const { container, rerender } = await show(correct('opened', '2026-12-16'));
    const submit = () => act(() => container.querySelector('form').requestSubmit());
    await submit();
    // The answer to a refusal is the same page with the deadline as it is now.
    await rerender(correct('changed-by-someone', '2027-01-29'));
    await submit();
    assert.deepEqual(
        calls().map(([, , sent]) => sent.seen_revision),
        ['opened', 'opened'],
    );
});
