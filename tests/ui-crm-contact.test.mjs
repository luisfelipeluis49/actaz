// The contact page (#395): an interaction is logged from the header, from the history or from a follow-up.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { answerVisit, setPage } from './support/crm-inertia-stub.mjs';
import { act, installDom, mount } from './support/dom.mjs';

installDom();
const React = await import('react');
const alias = { '@inertiajs/react': 'tests/support/crm-inertia-stub.mjs' };
const { default: ContactDetail } = await bundle(
    'resources/js/pages/Erp/Crm/ContactDetail.tsx',
    'ui-crm-contact',
    alias,
);

const CONTACT = {
    id: 3,
    name: 'Marina Lopes',
    email: 'marina@exemplo.test',
    phone: '(11) 90000-0000',
    contact_type: 'lead',
    status: 'active',
    source: 'website',
    created_at: '2027-03-02T12:00:00Z',
    anonymized_at: null,
};
const CALL = {
    id: 9,
    kind: 'ligacao',
    direction: 'entrada',
    occurred_at: '2027-03-03T15:00:00Z',
    author: 'Ana Souza',
    summary: 'Pediu um orçamento.',
    corrected: false,
    corrects_interaction_id: null,
    opportunity_id: null,
};
const PAGE = {
    firm: { name: 'Souza Advogados' },
    contact: CONTACT,
    subject: null,
    description: null,
    unreadable_texts: [],
    consents: [],
    can_revoke: false,
    can_erase: true,
    retention_due: null,
    interactions: { current_page: 1, data: [CALL], next_page_url: null },
    can_log_interactions: true,
    legal_interactions: true,
    opportunities: [],
    is_supervised: false,
    assisted_ids: [],
    assistant_options: null,
    assistant_manager_id: 1,
    opportunity_members: [],
    can_edit_opportunities: false,
    can_create_cases: false,
    follow_ups: [],
    can_manage_conflicts: false,
    checklists: [],
    checklist_templates: [],
    portal_access: null,
    can_manage_portal: false,
};

async function renderContact(props = {}, url = '/erp/crm/contacts/3') {
    installDom();
    const user = { name: 'Ana Souza', email: 'ana@escritorio.test' };
    setPage({ url, props: { auth: { user, permissions: [] } } });
    const page = (more) => React.createElement(ContactDetail, { ...PAGE, ...props, ...more });
    const view = await mount(page());
    return { update: (more) => view.rerender(page(more)) };
}

const dialog = () => document.querySelector('dialog[open]');
const button = (label, root = document) =>
    [...root.querySelectorAll('button')].find(
        (node) => (node.getAttribute('aria-label') ?? node.textContent) === label,
    );
const press = (label, root) => act(() => button(label, root).click());
const choose = (name, value) => act(() => document.querySelector(`input[name="${name}"][value="${value}"]`).click());
const write = (selector, value) =>
    act(() => {
        const field = document.querySelector(selector);
        const kind = field.tagName === 'TEXTAREA' ? window.HTMLTextAreaElement : window.HTMLInputElement;
        Object.getOwnPropertyDescriptor(kind.prototype, 'value').set.call(field, value);
        field.dispatchEvent(new window.Event('input', { bubbles: true }));
    });
const nextFrame = () => act(() => new Promise((done) => requestAnimationFrame(done)));
const lines = () => [...document.querySelectorAll('[data-interaction]')].map((line) => line.dataset.interaction);
const said = () =>
    [...document.querySelectorAll('[role="status"]')].map((node) => node.textContent).filter((words) => words !== '');
const visits = () => globalThis.__INERTIA_VISITS__;

async function fillCall() {
    await choose('kind', 'ligacao');
    await choose('direction', 'saida');
    await write('#interaction-when', '2027-03-04T10:30');
    await write('#interaction-summary', 'Confirmou o horário.');
}

await test('Contact: the button builds the form, and what is saved becomes a line of the history', async () => {
    const view = await renderContact();
    assert.equal(dialog(), null, 'no form until it is asked for');
    await press('Registrar interação');
    assert.equal(dialog().querySelector('h2').textContent, 'Registrar interação');
    await fillCall();
    await act(() => dialog().querySelector('button[type="submit"]').click());

    const [visit] = visits();
    assert.deepEqual([visit.method, visit.url], ['post', '/erp/crm/contacts/3/interactions']);
    assert.deepEqual(visit.data, {
        kind: 'ligacao',
        direction: 'saida',
        occurred_at: '2027-03-04T10:30',
        summary: 'Confirmou o horário.',
        for_scheduling: false,
        corrects_interaction_id: null,
        opportunity_id: null,
    });

    const saved = { ...CALL, id: 10, direction: 'saida', summary: 'Confirmou o horário.' };
    await view.update({ interactions: { ...PAGE.interactions, data: [saved, CALL] } });
    await act(() => answerVisit('onSuccess'));
    assert.equal(dialog(), null);
    assert.deepEqual(lines(), ['10', '9'], 'newest first');
    assert.deepEqual(said(), ['Interação registrada.']);
});

await test('Contact: a refused interaction stays open with the focus on what is wrong', async () => {
    await renderContact();
    await press('Registrar interação');
    await fillCall();
    await act(() => dialog().querySelector('button[type="submit"]').click());
    await act(() => answerVisit('onError', { summary: 'Escreva um resumo mais curto.' }));
    await nextFrame();
    const field = document.querySelector('#interaction-summary');
    assert.ok(dialog(), 'the dialog waits for the correction');
    assert.equal(field.getAttribute('aria-invalid'), 'true');
    assert.equal(document.activeElement.id, 'interaction-summary');
    assert.equal(field.value, 'Confirmou o horário.', 'nothing typed is lost');
});

await test('Contact: ?registrar=interacao, from a follow-up, arrives with the form open', async () => {
    await renderContact({}, '/erp/crm/contacts/3?registrar=interacao');
    assert.equal(dialog()?.querySelector('h2').textContent, 'Registrar interação');
    assert.ok(dialog().contains(document.activeElement), 'and focused');
});

await test('Contact: the line above the history opens into the same form, in place', async () => {
    await renderContact();
    await press('Registrar uma ligação, um e-mail, uma nota…');
    assert.equal(dialog(), null);
    assert.equal(document.querySelectorAll('#interaction-form').length, 1);
    await write('#interaction-summary', 'Rascunho');
    await press('Cancelar');
    assert.equal(document.querySelectorAll('#interaction-form').length, 0);
    await press('Registrar interação');
    assert.equal(document.querySelector('#interaction-summary').value, 'Rascunho', 'a draft waits for its author');
});

await test('Contact: a correction names the entry it corrects', async () => {
    await renderContact();
    const correct = [...document.querySelectorAll('[data-interaction="9"] button')].at(-1);
    await act(() => correct.click());
    assert.equal(dialog().querySelector('h2').textContent, 'Registrar correção');
    assert.equal(document.querySelector('#interaction-when').value, '2027-03-03T12:00', 'in the time of Brasília');
    await write('#interaction-summary', 'Pediu dois orçamentos.');
    await act(() => dialog().querySelector('button[type="submit"]').click());
    const { data } = visits()[0];
    assert.deepEqual([data.corrects_interaction_id, data.summary], [9, 'Pediu dois orçamentos.']);
});

await test('Contact: who may not log interactions gets no form, not even by the address', async () => {
    await renderContact({ can_log_interactions: false }, '/erp/crm/contacts/3?registrar=interacao');
    assert.equal(dialog(), null);
    assert.equal(button('Registrar interação'), undefined);
    assert.deepEqual(lines(), ['9'], 'the history is there to read');
});

await test('Contact: erasing the data waits for a second, deliberate step', async () => {
    await renderContact();
    await press('Mais');
    const erase = [...document.querySelectorAll('[role="menuitem"]')].at(-1);
    await act(() => erase.click());
    assert.equal(document.activeElement.textContent, 'Cancelar', 'the safe choice has the focus');
    assert.deepEqual(visits(), []);
    await act(() => dialog().querySelector('button[type="submit"]').click());
    assert.deepEqual([visits()[0].method, visits()[0].url], ['post', '/erp/crm/contatos/3/eliminacao']);
});

const opportunity = (id, status) => ({
    id,
    title: `Assunto ${id}`,
    practice_area: 'familia',
    responsible_member_id: null,
    assistant_membership_id: null,
    responsible_name: null,
    status,
    loss_reason: null,
    stage_name: 'Etapa',
});

/** Where "Cadastrar processo" leads in the menu of each opportunity. */
async function caseLinks(can_create_cases) {
    const opportunities = [opportunity(1, 'open'), opportunity(2, 'won'), opportunity(3, 'lost')];
    await renderContact({ opportunities, can_create_cases, can_edit_opportunities: true });
    const targets = [];
    for (const { title } of opportunities) {
        await press(`Ações de ${title}`);
        const items = [...document.querySelectorAll('[role="menuitem"]')];
        assert.ok(
            items.some((item) => item.textContent === 'Editar oportunidade'),
            'the menu is open',
        );
        const link = items.find((item) => item.textContent === 'Cadastrar processo');
        targets.push(link?.getAttribute('href') ?? null);
        await press(`Ações de ${title}`);
    }
    return targets;
}

await test('Opportunities: only a won one leads to a new case, and only for who may register cases', async () => {
    assert.deepEqual(await caseLinks(true), [null, '/erp/juridico/processos/novo?oportunidade=2', null]);
    assert.deepEqual(await caseLinks(false), [null, null, null]);
});

/** The people offered in the edit dialog, and the chosen one. */
async function peopleInDialog(changes) {
    await renderContact({
        opportunities: [{ ...opportunity(2, 'won'), ...changes }],
        opportunity_members: [{ id: 7, name: 'Ana Souza' }],
        can_edit_opportunities: true,
    });
    await press('Ações de Assunto 2');
    const edit = [...document.querySelectorAll('[role="menuitem"]')].find(
        (item) => item.textContent === 'Editar oportunidade',
    );
    await act(() => edit.click());
    const select = document.querySelector('select[name="responsible_member_id"]');
    return [select.value, [...select.options].map((option) => option.textContent)];
}

await test('Opportunities: the edit of a closed one keeps a person who left', async () => {
    const left = { responsible_member_id: 9, responsible_name: 'Usuário removido (3f2a)' };
    const [chosen, people] = await peopleInDialog(left);
    assert.equal(chosen, '9');
    assert.deepEqual(people.slice(-2), ['Ana Souza', 'Usuário removido (3f2a)']);
    const [, usual] = await peopleInDialog({ responsible_member_id: 7, responsible_name: 'Ana Souza' });
    assert.equal(usual.filter((name) => name === 'Ana Souza').length, 1);
});

const INVITED = { status: 'convidado', invited_at: '2027-03-02T12:00:00Z', last_login_at: null };
const portalProps = (extra = {}) => ({ can_manage_portal: true, portal_access: INVITED, ...extra });

await test('Contact: the portal card says what became of the invitation e-mail', async () => {
    await renderContact(portalProps({ portal_invitation_mail: 'sent' }));
    assert.match(document.body.textContent, /E-mail do convite\s*Enviado/);
    assert.doesNotMatch(document.body.textContent, /não chegou ao cliente/);

    await renderContact(portalProps({ portal_invitation_mail: 'failed' }));
    assert.match(document.body.textContent, /Não entregue/);
    assert.match(document.body.textContent, /O e-mail do convite não chegou ao cliente/);
});

await test('Contact: a refused invitation says why, next to the button', async () => {
    await renderContact(portalProps({ portal_access: null }));
    await press('Convidar para o portal');
    assert.equal(visits().at(-1).url, '/erp/crm/contacts/3/portal/convite');
    await act(() => answerVisit('onError', { portal: 'O convite não foi enviado.' }));
    assert.equal(document.querySelector('[role="alert"]').textContent.trim(), 'O convite não foi enviado.');
});

await test('Contact: a text that no key opens is named, and the triage starts with an empty field', async () => {
    await renderContact({ unreadable_texts: ['subject'], description: 'Relato', assisted_ids: [8] });
    assert.match(document.body.textContent, /Texto ilegível: fale com o suporte/);
    await press('Mais');
    const triage = [...document.querySelectorAll('[role="menuitem"]')].find((i) => i.textContent === 'Editar triagem');
    await act(() => triage.click());
    assert.equal(dialog().querySelector('input[name="subject"]').value, '');
    assert.equal(dialog().querySelector('textarea[name="description"]').value, 'Relato');
    assert.equal(dialog().textContent.match(/Deixe em branco para mantê-lo/g).length, 1);
});

await test('a case of the client whose text cannot be read is not said to have no number (#519)', async () => {
    const lost = { id: 3, title: 'Texto ilegível: fale com o suporte', case_number: null, status: 'active' };
    await renderContact({
        can_view_cases: true,
        client_cases: [{ ...lost, is_sealed: true, has_unreadable_text: true }],
    });
    assert.match(document.body.textContent, /Número CNJ ilegível/);
    assert.doesNotMatch(document.body.textContent, /Sem número CNJ/);
});
