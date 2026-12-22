// Brazilian legal workflows (#218): launcher cards, rollout gating, workflow_key submission and draft labelling on runs.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { act, installDom, mount } from './support/dom.mjs';
import { $, buttonNamed, bundleAssistant, click, start, type, unmountAll, until } from './support/assistant.mjs';
import { setPage } from './support/inertia-stub.mjs';

installDom();
const React = await import('react');
const parts = await bundleAssistant('ui-legal-workflows');
const { Answer, AuditAnswer, LegalWorkflowPicker, PageComposer, WorkflowRunBadge } = parts;
const h = React.createElement;

const DISCLAIMER = 'Minuta gerada por IA para revisão do advogado responsável; não protocolar sem conferência.';

function workflow(key, label, extra = {}) {
    return {
        key,
        label,
        description: `Descrição de ${label}`,
        prompt_version: '2026-12-20.v1',
        legal_review_status: 'pending_attorney_review',
        requires_case: false,
        draft_disclaimer: DISCLAIMER,
        default_prompt_hint: `Roteiro sugerido: ${label}`,
        ...extra,
    };
}

const WORKFLOWS = [
    workflow('revisao_contratual', 'Revisão contratual (Playbook)'),
    workflow('resposta_lgpd', 'Minuta de resposta LGPD (Art. 18)'),
    workflow('resumo_publicacoes', 'Resumo de publicações e andamentos (DJEN)', { requires_case: true }),
];

function reset() {
    installDom();
    setPage({ url: '/erp/juridico/agentes', props: { auth: { user: { name: 'Ana' }, permissions: [] } } });
    globalThis.__INERTIA_ERRORS__ = undefined;
    globalThis.__INERTIA_FORM_ERRORS__ = undefined;
}

function renderPicker(props = {}) {
    reset();
    const selections = [];
    const base = { workflows: WORKFLOWS, enabled: true, selectedKey: '', onSelect: (item) => selections.push(item) };
    return mount(h(LegalWorkflowPicker, { ...base, ...props })).then((view) => ({ ...view, selections }));
}

const option = (root, key) => root.querySelector(`[data-workflow-option="${key}"]`);
const radio = (root, key) => option(root, key)?.querySelector('input[type="radio"]');
const count = (root, selector) => root.querySelectorAll(selector).length;
const text = (root, selector) => root.querySelector(selector)?.textContent ?? null;

await test('disabled rollout: cards visible with pending-review badges, selection locked, notice shown', async () => {
    const view = await renderPicker({ enabled: false });
    const root = view.container;
    assert.equal(text(root, 'legend'), 'Fluxos jurídicos especializados');
    assert.equal(count(root, '[data-workflow-option]'), 4, 'free-form + 3 workflows');
    assert.equal(count(root, '[data-workflow-pending-review]'), 3);
    assert.match(text(root, '[data-workflow-pending-review]') ?? '', /Aguardando revisão jurídica/);
    for (const item of WORKFLOWS) {
        assert.equal(radio(root, item.key)?.disabled, true, `${item.key} is disabled`);
    }
    assert.equal(radio(root, '')?.disabled, false, 'free-form stays usable');
    assert.equal(radio(root, '')?.checked, true);
    const notice = root.querySelector('[role="note"][data-workflow-rollout-notice]');
    assert.match(notice?.textContent ?? '', /aguardam revisão jurídica antes da ativação/);
    assert.equal(notice?.textContent?.includes('LEGAL_WORKFLOWS_ENABLED'), false);
    assert.match(notice?.textContent ?? '', /consulta livre continua disponível/);
    await act(() => radio(root, 'resposta_lgpd')?.click());
    assert.equal(view.selections.length, 0, 'disabled cards never select');
});

await test('enabled: badges, selection callback, disclaimer and inline workflow_key error', async () => {
    let view = await renderPicker();
    let root = view.container;
    assert.equal(Boolean(root.querySelector('[data-workflow-rollout-notice]')), false);
    assert.equal(count(root, '[data-workflow-plan-approval]'), 3);
    assert.match(text(root, '[data-workflow-plan-approval]') ?? '', /Aprovação de plano obrigatória/);
    assert.equal(count(root, '[data-workflow-requires-case]'), 1);
    assert.match(
        option(root, 'resumo_publicacoes')?.textContent ?? '',
        /Requer processo vinculado/,
        'requires_case hint on DJEN summary',
    );
    assert.match(text(root, '[data-workflow-version]') ?? '', /^v\. 2026-12-20\.v1$/);
    await act(() => radio(root, 'revisao_contratual')?.click());
    assert.deepEqual(
        view.selections.map((item) => item?.key ?? null),
        ['revisao_contratual'],
    );

    view = await renderPicker({ selectedKey: 'resposta_lgpd', error: 'Fluxo jurídico inválido.' });
    root = view.container;
    assert.equal(radio(root, 'resposta_lgpd')?.checked, true);
    assert.match(text(root, '[role="note"][data-workflow-draft-disclaimer]') ?? '', /não protocolar sem conferência/);
    assert.equal(text(root, '[role="alert"][data-workflow-error]'), 'Fluxo jurídico inválido.');
    const describedBy = root.querySelector('fieldset')?.getAttribute('aria-describedby') ?? '';
    assert.equal(root.querySelector('[data-workflow-error]')?.id ?? null, describedBy);
    await act(() => radio(root, '')?.click());
    assert.equal(view.selections.at(-1), null, 'Consulta livre clears the selection');
});

await test('enabled pending review still flags the catalog status', async () => {
    const view = await renderPicker();
    assert.equal(count(view.container, '[data-workflow-pending-review]'), 3);
    const reviewed = await renderPicker({
        workflows: [workflow('resposta_lgpd', 'LGPD', { legal_review_status: 'approved' })],
    });
    assert.equal(count(reviewed.container, '[data-workflow-pending-review]'), 0);
});

async function renderComposer(props = {}) {
    await unmountAll();
    const cases = [{ id: 9, label: 'Lima x Banco', is_sealed: false }];
    const all = { cases, workflowsEnabled: true, workflows: WORKFLOWS, ...props };
    return start(parts, () => [h(PageComposer, { key: 'composer', ...all })], { url: '/erp/juridico/agentes' });
}

const field = () => $('textarea[name="prompt"]');
const send = () => click(buttonNamed('Enviar'));
const asked = (view) => view.server.calls.filter((call) => call.method === 'POST');
const pick = (key) => click(radio(document, key));

await test('composer: a workflow suggests its words, keeps typed ones and posts workflow_key', async () => {
    const view = await renderComposer();
    await pick('resumo_publicacoes');
    assert.equal(field().value, 'Roteiro sugerido: Resumo de publicações e andamentos (DJEN)');
    assert.match(text(document, '[data-workflow-draft-disclaimer]') ?? '', /Minuta para revisão do advogado/);
    await pick('revisao_contratual');
    assert.equal(field().value, 'Roteiro sugerido: Revisão contratual (Playbook)', 'untouched suggestion follows');
    await type(field(), 'Revise a cláusula de foro');
    await pick('resposta_lgpd');
    assert.equal(field().value, 'Revise a cláusula de foro', 'typed words kept');
    await send();
    await until(() => asked(view).length === 1, 'the request');
    const [{ path, body }] = asked(view);
    assert.equal(path, '');
    assert.equal(body.workflow_key, 'resposta_lgpd');
    assert.equal('legal_case_id' in body, false);
});

await test('composer: a free question omits workflow_key; refusals render where they were chosen', async () => {
    let view = await renderComposer({ workflowsEnabled: false });
    assert.equal(Boolean($('[data-workflow-rollout-notice]')), true);
    await type(field(), 'Uma pergunta qualquer');
    await send();
    await until(() => asked(view).length === 1, 'the request');
    assert.equal('workflow_key' in asked(view)[0].body, false);

    view = await renderComposer();
    const pending = 'Os fluxos jurídicos especializados aguardam revisão jurídica antes da ativação.';
    await pick('resumo_publicacoes');
    view.server.refuse(422, pending, { workflow_key: [pending] });
    await send();
    await until(() => Boolean($('[data-workflow-error]')), 'the refusal at the workflows');
    assert.match(text(document, '[role="alert"][data-workflow-error]') ?? '', /aguardam revisão jurídica/);

    const missing = 'Selecione um processo para executar o resumo de publicações.';
    view.server.refuse(422, missing, { legal_case_id: [missing] });
    await send();
    await until(() => document.body.textContent.includes(missing), 'the refusal under the text');
    assert.equal(document.activeElement?.getAttribute('name') ?? null, 'legal_case_id');
});

const WORKFLOW_RUN = {
    workflow_key: 'resposta_lgpd',
    workflow_label: 'Minuta de resposta LGPD (Art. 18)',
    prompt_version: '2026-12-20.v1',
    draft_disclaimer: DISCLAIMER,
};

function sessionRun(extra = {}) {
    return {
        id: 7,
        status: 'completed',
        prompt: 'Responder ao titular',
        plan_revision: 1,
        plan: [],
        proposals: [],
        answer: 'Prezado titular, ...',
        citations: [],
        has_uncited_claims: false,
        error_code: null,
        tokens_used: 10,
        token_budget: 100,
        created_at: '2026-12-20T10:00:00Z',
        finished_at: null,
        subtasks: [],
        ...extra,
    };
}

function auditRun(extra = {}) {
    return { ...sessionRun(extra), citation_verification_unavailable: false, fabricated_citations: [], ...extra };
}

function assertWorkflowLabelled(root) {
    assert.equal(text(root, '[data-workflow-run-label]'), 'Fluxo: Minuta de resposta LGPD (Art. 18)');
    assert.equal(text(root, '[data-workflow-run-version]'), 'v. 2026-12-20.v1');
    const note = root.querySelector('[role="note"][data-workflow-run-disclaimer]');
    assert.match(note?.textContent ?? '', /Minuta para revisão do advogado: Minuta gerada por IA/);
}

await test('WorkflowRunBadge: label fallback, version and disclaimer; nothing for free-form runs', async () => {
    reset();
    let view = await mount(h(WorkflowRunBadge, { run: WORKFLOW_RUN }));
    assertWorkflowLabelled(view.container);
    view = await mount(h(WorkflowRunBadge, { run: { workflow_key: 'resposta_lgpd', draft_disclaimer: '  ' } }));
    assert.equal(text(view.container, '[data-workflow-run-label]'), 'Fluxo: resposta_lgpd');
    assert.equal(Boolean(view.container.querySelector('[data-workflow-run-disclaimer]')), false);
    assert.equal(Boolean(view.container.querySelector('[data-workflow-run-version]')), false);
    view = await mount(h(WorkflowRunBadge, { run: { workflow_key: null } }));
    assert.equal(view.container.innerHTML, '');
});

await test('the answer of a card and AuditAnswer label workflow drafts above the answer', async () => {
    await unmountAll();
    reset();
    let view = await mount(h(Answer, { run: sessionRun(WORKFLOW_RUN) }));
    assertWorkflowLabelled(view.container);
    const html = view.container.innerHTML;
    assert.ok(html.indexOf('data-workflow-run-disclaimer') < html.indexOf('Prezado titular'), 'banner precedes answer');
    view = await mount(h(Answer, { run: sessionRun() }));
    assert.equal(Boolean(view.container.querySelector('[data-workflow-run]')), false);

    view = await mount(h(AuditAnswer, { run: auditRun(WORKFLOW_RUN) }));
    assertWorkflowLabelled(view.container);
    view = await mount(h(AuditAnswer, { run: auditRun({ workflow_key: null }) }));
    assert.equal(Boolean(view.container.querySelector('[data-workflow-run]')), false);
});
