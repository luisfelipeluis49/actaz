// pt-BR editorial checklist on agent drafts (#219): advisory, read-only hints on the run answer
// and on save_vault_draft proposals. Never rewrites the draft; the lawyer stays the author.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { installDom, mount } from './support/dom.mjs';
import { bundleAssistant, start, unmountAll } from './support/assistant.mjs';
import { setPage } from './support/inertia-stub.mjs';

installDom();
const React = await import('react');
const parts = await bundleAssistant('ui-draft-lint');
const { ActionList, Answer, DraftLintHints } = parts;
const h = React.createElement;

const DRAFT = 'Claro! Segue a minuta.\n\n**Importante:** o prazo é de 15 dias úteis.\n  Espaços   preservados.';
const HINTS = [
    {
        rule_id: 'chatbot_residue',
        rule_label: 'Resíduo de chatbot',
        explanation: 'Abertura típica de assistente de conversa; avalie se cabe numa peça.',
        start: 0,
        end: 6,
        line: 1,
        excerpt: 'Claro!',
    },
    {
        rule_id: 'decorative_markdown',
        rule_label: 'Markdown decorativo',
        explanation: 'Negrito em Markdown não é formatado no documento final.',
        start: 24,
        end: 40,
        line: 3,
        excerpt: '**Importante:**',
    },
];

function run(extra = {}) {
    return {
        id: 7,
        status: 'completed',
        prompt: 'Redija a contestação',
        plan_revision: 1,
        plan: [],
        proposals: [],
        answer: DRAFT,
        draft_lint_hints: HINTS,
        citations: [],
        has_uncited_claims: false,
        error_code: null,
        tokens_used: 10,
        token_budget: 100,
        created_at: '2026-12-20T09:00:00Z',
        finished_at: '2026-12-20T09:01:00Z',
        subtasks: [],
        ...extra,
    };
}

function proposal(extra = {}) {
    return {
        id: 31,
        agent_type: 'drafting',
        agent_label: 'Redação',
        kind: 'save_vault_draft',
        status: 'pending',
        title: 'Minuta de contestação',
        legal_case_id: 5,
        payload: { title: 'Minuta de contestação', content: DRAFT, kind: 'peticao', legal_case_id: 5 },
        draft_lint_hints: HINTS,
        executed_record_type: null,
        executed_record_id: null,
        created_at: '2026-12-20T09:00:00Z',
        decided_at: null,
        ...extra,
    };
}

async function render(element) {
    installDom();
    setPage({ url: '/erp/juridico/agentes/3', props: {} });
    return mount(element);
}

/** What an unfolded card shows of a run's result: its answer, then the actions to decide. */
async function renderRun(extra) {
    await unmountAll();
    const shown = run(extra);
    const views = () => [
        shown.answer && h(Answer, { key: 'answer', run: shown }),
        h(ActionList, { key: 'actions', run: shown }),
    ];
    return start(parts, views, { url: '/erp/juridico/agentes/3' });
}

const panels = (root = document) => [...root.querySelectorAll('[data-draft-lint]')];
const buttonLabels = () => [...document.querySelectorAll('button')].map((b) => b.textContent.trim());

await test('renders nothing when hints are empty or missing', async () => {
    for (const hints of [undefined, null, []]) {
        const { container } = await render(h(DraftLintHints, { hints }));
        assert.equal(container.innerHTML, '');
    }
    await renderRun({ draft_lint_hints: undefined, answer: 'Resposta sem pontos.' });
    assert.equal(panels().length, 0);
});

await test('lists rule label, line, exact excerpt, explanation and the authorship note', async () => {
    await render(h(DraftLintHints, { hints: HINTS }));
    const panel = document.querySelector('details[data-draft-lint]');
    assert.ok(Boolean(panel));
    assert.equal(panel?.open, false);
    assert.equal(
        panel?.querySelector('summary')?.textContent ?? null,
        'Checklist de revisão editorial — 2 pontos para revisar',
    );
    assert.match(
        panel?.querySelector('[role="note"]')?.textContent ?? '',
        /somente leitura.*autoria e a edição final são do advogado/,
    );
    const items = [...document.querySelectorAll('[data-draft-lint-hint]')];
    assert.deepEqual(
        items.map((item) => item.querySelector('[data-tone="warning"]')?.textContent ?? null),
        ['Resíduo de chatbot', 'Markdown decorativo'],
    );
    assert.deepEqual(
        items.map((item) => item.querySelector('[data-draft-lint-line]')?.textContent ?? null),
        ['Linha 1', 'Linha 3'],
    );
    assert.deepEqual(
        items.map((item) => item.querySelector('mark[data-draft-lint-excerpt]')?.textContent ?? null),
        ['Claro!', '**Importante:**'],
    );
    assert.match(items[1]?.textContent ?? '', /Negrito em Markdown não é formatado/);
});

await test('singular summary for a single hint', async () => {
    await render(h(DraftLintHints, { hints: [HINTS[0]] }));
    assert.match(document.querySelector('summary')?.textContent ?? '', /— 1 ponto para revisar$/);
});

await test('run answer: hints render below the formatted answer, with no rewrite action', async () => {
    await renderRun();
    const found = panels();
    assert.equal(found.length, 1);
    const answer = document.querySelector('section[aria-label="Resposta"] .ax-foldable-text');
    assert.equal(answer?.querySelector('strong')?.textContent ?? null, 'Importante:');
    assert.ok(answer?.textContent.includes('Claro! Segue a minuta.'));
    assert.ok(answer?.textContent.includes('  Espaços   preservados.'));
    assert.equal(answer?.nextElementSibling?.hasAttribute('data-draft-lint') ?? false, true);
    assert.deepEqual(buttonLabels(), []);
    assert.doesNotMatch(document.body.textContent, /humaniz|reescrev|disfar|ocultar uso/i);
});

await test('save_vault_draft proposal: verbatim draft text plus hints, only approve/reject buttons', async () => {
    await renderRun({ answer: null, draft_lint_hints: [], proposals: [proposal()] });
    const card = document.querySelector('li.rounded-control');
    const found = panels(card ?? document);
    assert.equal(found.length, 1);
    assert.equal(document.querySelector('[data-vault-draft-content]')?.textContent ?? null, DRAFT);
    assert.equal(found[0]?.querySelectorAll('[data-draft-lint-hint]').length ?? 0, 2);
    assert.deepEqual(buttonLabels(), ['Aprovar', 'Rejeitar']);
    assert.doesNotMatch(document.body.textContent, /humaniz|reescrev|disfar/i);
});

await test('other proposal kinds never show the checklist', async () => {
    const task = proposal({ kind: 'create_task', payload: { title: 'Tarefa' }, draft_lint_hints: HINTS });
    await renderRun({ answer: null, draft_lint_hints: [], proposals: [task] });
    assert.equal(panels().length, 0);
    assert.equal(Boolean(document.querySelector('[data-vault-draft-content]')), false);
});

await test('redacted save_vault_draft proposal renders neither draft preview nor checklist', async () => {
    const redacted = proposal({
        payload: { redacted: 'Processo restrito' },
        draft_lint_hints: [],
    });
    await renderRun({ answer: null, draft_lint_hints: [], proposals: [redacted] });
    assert.equal(panels().length, 0);
    assert.equal(Boolean(document.querySelector('[data-vault-draft-content]')), false);
    assert.doesNotMatch(document.body.textContent, /Ver texto da minuta|Checklist de revisão editorial/);
});

await unmountAll();
