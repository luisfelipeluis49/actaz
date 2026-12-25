// Plain-language case-act explanations (#220): lawyer review section on the dossier and the Client Portal cards.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { act, installDom, mount } from './support/dom.mjs';
import { setPage } from './support/inertia-stub.mjs';

installDom();
const React = await import('react');
const alias = { '@inertiajs/react': 'tests/support/inertia-stub.mjs' };
const { default: Section } = await bundle(
    'resources/js/components/law/explanations/CaseActExplanationsSection.tsx',
    'ui-case-act-explanations-section',
    alias,
);
const { default: PortalActExplanations } = await bundle(
    'resources/js/components/portal/PortalActExplanations.tsx',
    'ui-case-act-explanations-portal',
    alias,
);
const h = React.createElement;

const ACTS = [
    {
        source_kind: 'publication',
        source_id: 12,
        act_date: '2026-03-01',
        preview: 'Intimação da parte autora para manifestação sobre o laudo pericial.',
    },
    { source_kind: 'process_movement', source_id: 34, act_date: '2026-02-27', preview: 'Conclusos para despacho' },
];

function explanation(id, extra = {}) {
    return {
        id,
        source_kind: 'publication',
        source_id: 12,
        act_kind: 'citacao',
        act_kind_label: 'Citação',
        act_date: '2026-03-01',
        draft_text: `Rascunho ${id}: o réu foi citado.`,
        approved_text: null,
        status: 'draft',
        status_label: 'Rascunho aguardando aprovação',
        used_fallback: false,
        guard_rejected_tokens: [],
        model_name: null,
        portal_visible: false,
        whatsapp_sent_at: null,
        whatsapp_channel_mode: null,
        approved_at: null,
        rejected_at: null,
        revision: 1,
        can_send_whatsapp: true,
        ...extra,
    };
}

async function renderSection(props = {}) {
    installDom();
    window.confirm = () => true;
    setPage({ url: '/erp/juridico/cases/7', props: {} });
    globalThis.__INERTIA_ERRORS__ = undefined;
    globalThis.__INERTIA_FORM_ERRORS__ = undefined;
    const all = { caseId: 7, isSealed: false, canManage: true, explanations: [], explainableActs: ACTS, ...props };
    return mount(h(Section, all));
}

const calls = () => globalThis.__INERTIA_CALLS__;
const $ = (selector, root = document) => root.querySelector(selector);
const text = (selector, root = document) => $(selector, root)?.textContent ?? null;
const item = (id) => $(`[data-explanation-id="${id}"]`);
const buttonByText = (label, root = document) =>
    [...root.querySelectorAll('button')].find((b) => b.textContent.trim() === label);

function setValue(element, value) {
    const protos = { SELECT: window.HTMLSelectElement, TEXTAREA: window.HTMLTextAreaElement };
    const proto = protos[element.tagName] ?? window.HTMLInputElement;
    Object.getOwnPropertyDescriptor(proto.prototype, 'value').set.call(element, value);
    element.dispatchEvent(new window.Event(element.tagName === 'SELECT' ? 'change' : 'input', { bubbles: true }));
}

/** The forms are built from their buttons (#395). */
const unfold = (label, root) => act(() => buttonByText(label, root).click());
const generateForm = async () => {
    await unfold('Novo rascunho');
    return $('form[aria-label="Gerar novo rascunho"]');
};
const reviewFormOf = async (id, label = 'Revisar e aprovar') => {
    await unfold(label, item(id));
    return $(`[data-review-form="${id}"]`);
};

async function submit(form) {
    await act(() => form.dispatchEvent(new window.Event('submit', { bubbles: true, cancelable: true })));
}

await test('sealed case hides the section completely, even with data', async () => {
    await renderSection({ isSealed: true, explanations: [explanation(1)] });
    assert.equal(Boolean($('#case-act-explanations')), false);
    assert.doesNotMatch(document.body.textContent, /linguagem simples/);
});

await test('strict_seal hides the section (defence in depth) and fallback server errors surface inline', async () => {
    const confidentiality = { is_sealed: false, strict_seal: true };
    await renderSection({
        isSealed: confidentiality.is_sealed || confidentiality.strict_seal,
        explanations: [explanation(1)],
    });
    assert.equal(Boolean($('#case-act-explanations')), false);

    await renderSection({ explanations: [explanation(8)] });
    globalThis.__INERTIA_ERRORS__ = { error: 'Falha inesperada ao gerar rascunho.' };
    const genForm = await generateForm();
    await act(() => setValue($('select[name="act"]', genForm), 'publication:12'));
    await submit(genForm);
    assert.equal(text('[role="alert"]', genForm), 'Falha inesperada ao gerar rascunho.');

    globalThis.__INERTIA_ERRORS__ = { general: 'Conflito genérico no servidor.' };
    const reviewForm = await reviewFormOf(8);
    await submit(reviewForm);
    assert.equal(text('[role="alert"]', reviewForm), 'Conflito genérico no servidor.');
});

await test('hidden when there is nothing to show; read-only viewers get no generate form', async () => {
    await renderSection({ explainableActs: [] });
    assert.equal(Boolean($('#case-act-explanations')), false);
    await renderSection({ canManage: false, explanations: [explanation(1)] });
    assert.equal(Boolean(buttonByText('Novo rascunho')), false);
    assert.equal(Boolean(buttonByText('Revisar e aprovar')), false);
    assert.match(text('[data-explanation-id="1"]'), /Rascunho 1/);
});

await test('open case: header, subtitle and the generate form posts the chosen act', async () => {
    await renderSection();
    assert.equal(text('#case-act-explanations'), 'Explicações em linguagem simples para o cliente');
    assert.match(document.body.textContent, /aprovação de um advogado/);
    assert.match(document.body.textContent, /Nenhuma explicação gerada/);
    const form = await generateForm();
    const options = [...$('select[name="act"]', form).options].map((o) => o.textContent);
    assert.match(options[1], /^Publicação · 01\/03\/2026 — Intimação/);
    assert.match(options[2], /^Movimentação · 27\/02\/2026 — Conclusos para despacho$/);
    const kinds = [...$('select[name="act_kind"]', form).options].map((o) => o.textContent);
    assert.deepEqual(kinds.slice(1, 5), ['Citação', 'Audiência', 'Sentença', 'Trânsito em julgado']);

    await submit(form);
    assert.deepEqual(calls(), [], 'no act selected: nothing posted');
    assert.equal(text('[role="alert"]', form), 'Selecione o ato que deseja explicar.');

    await act(() => setValue($('select[name="act"]', form), 'process_movement:34'));
    await act(() => setValue($('select[name="act_kind"]', form), 'despacho'));
    await act(() => buttonByText('Gerar rascunho', form).click());
    assert.deepEqual(calls(), [
        [
            'post',
            '/erp/juridico/cases/7/explicacoes',
            { source_kind: 'process_movement', source_id: 34, act_kind: 'despacho' },
        ],
    ]);
    assert.equal(Boolean($('form[aria-label="Gerar novo rascunho"]')), false, 'saved: a button again');
});

await test('generate form surfaces server validation errors inline', async () => {
    await renderSection();
    globalThis.__INERTIA_ERRORS__ = { source_id: 'O ato informado não pertence a este processo.' };
    const form = await generateForm();
    await act(() => setValue($('select[name="act"]', form), 'publication:12'));
    await submit(form);
    assert.deepEqual(calls()[0][2], { source_kind: 'publication', source_id: 12, act_kind: null });
    assert.equal(text('[role="alert"]', form), 'O ato informado não pertence a este processo.');
});

await test('numeric-fact guard: rejected tokens banner, deterministic fallback and verified badge', async () => {
    await renderSection({
        explanations: [
            explanation(1, { used_fallback: true, guard_rejected_tokens: ['R$ 50.000,00', '15 dias'] }),
            explanation(2, { used_fallback: true }),
            explanation(3, { model_name: 'gemini-2.5-flash' }),
        ],
    });
    const note = $('[role="note"][data-guard="rejected"]', item(1));
    assert.equal(
        note?.textContent ?? null,
        'Guarda numérica ativada: o texto sugerido continha dados fora dos fatos (R$ 50.000,00, 15 dias) e foi substituído por modelo seguro.',
    );
    assert.equal(Boolean($('[data-guard="verified"]', item(1))), false);
    assert.equal(text('[data-guard="fallback"]', item(2)), 'Modelo determinístico seguro');
    assert.equal(Boolean($('[role="note"]', item(2))), false);
    assert.equal(text('[data-guard="verified"]', item(3)), 'Fatos numéricos verificados');
    assert.equal(text('[data-explanation-status]', item(3)), 'Rascunho');
    assert.equal(text('[data-act-date]', item(3)), '01/03/2026');
});

await test('approve posts the edited text, channels and the fresh revision', async () => {
    const view = await renderSection({ explanations: [explanation(5, { revision: 3 })] });
    // A newer revision arrives (another tab approved meanwhile): the form must post the latest one.
    await view.rerender(
        h(Section, {
            caseId: 7,
            isSealed: false,
            canManage: true,
            explanations: [explanation(5, { revision: 4 })],
            explainableActs: ACTS,
        }),
    );
    const form = await reviewFormOf(5);
    const textarea = $('textarea[name="approved_text"]', form);
    assert.equal(textarea.value, 'Rascunho 5: o réu foi citado.');
    assert.equal($('input[name="publish_to_portal"]', form).checked, true);
    assert.equal($('input[name="send_whatsapp"]', form).checked, false);
    assert.ok(Boolean(buttonByText('Aprovar explicação', form)));

    await act(() => setValue(textarea, 'O réu foi citado e tem prazo para responder.'));
    await act(() => $('input[name="send_whatsapp"]', form).click());
    assert.ok(Boolean(buttonByText('Aprovar e enviar', form)));
    await act(() => buttonByText('Aprovar e enviar', form).click());
    assert.deepEqual(calls(), [
        [
            'post',
            '/erp/juridico/cases/7/explicacoes/5/aprovar',
            {
                approved_text: 'O réu foi citado e tem prazo para responder.',
                publish_to_portal: true,
                send_whatsapp: true,
                revision: 4,
            },
        ],
    ]);
});

await test('a confidencial case offers the portal only, never WhatsApp', async () => {
    await renderSection({ explanations: [explanation(5, { can_send_whatsapp: false })] });
    const form = await reviewFormOf(5);
    assert.ok($('input[name="publish_to_portal"]', form));
    assert.equal($('input[name="send_whatsapp"]', form), null);
    assert.match(form.textContent, /não é enviada por WhatsApp.+assistente de lá não fala sobre este processo/);
    await act(() => buttonByText('Aprovar explicação', form).click());
    assert.equal(calls()[0][2].send_whatsapp, false);
});

await test('approve refuses an empty text and shows server conflicts inline', async () => {
    await renderSection({
        explanations: [
            explanation(5, { approved_text: 'Texto já aprovado', status: 'approved', portal_visible: true }),
        ],
    });
    const form = await reviewFormOf(5, 'Alterar texto e canais');
    assert.equal($('textarea[name="approved_text"]', form).value, 'Texto já aprovado');
    await act(() => setValue($('textarea[name="approved_text"]', form), '   '));
    await submit(form);
    assert.deepEqual(calls(), []);
    assert.match(text('[role="alert"]', form) ?? '', /Informe o texto aprovado/);

    globalThis.__INERTIA_ERRORS__ = { revision: 'A explicação foi alterada por outro usuário.' };
    await act(() => setValue($('textarea[name="approved_text"]', form), 'Novo texto'));
    await submit(form);
    assert.equal(calls().length, 1);
    assert.ok(
        [...form.querySelectorAll('[role="alert"]')].some((a) => /alterada por outro usuário/.test(a.textContent)),
    );
});

await test('reject asks first and posts only the fresh revision', async () => {
    await renderSection({ explanations: [explanation(9, { revision: 4 })] });
    await reviewFormOf(9);
    window.confirm = () => false;
    await act(() => buttonByText('Rejeitar', item(9)).click());
    assert.deepEqual(calls(), [], 'answered no: nothing posted');
    window.confirm = () => true;
    await act(() => buttonByText('Rejeitar', item(9)).click());
    assert.deepEqual(calls(), [['post', '/erp/juridico/cases/7/explicacoes/9/rejeitar', { revision: 4 }]]);
});

await test('sent and rejected explanations are read-only with their timestamps and delivery badges', async () => {
    await renderSection({
        explanations: [
            explanation(1, {
                status: 'sent',
                approved_text: 'Texto enviado ao cliente.',
                portal_visible: true,
                approved_at: '2026-03-02T13:00:00Z',
                whatsapp_sent_at: '2026-03-02T13:01:00Z',
                whatsapp_channel_mode: 'utility_template',
            }),
            explanation(2, { status: 'rejected', rejected_at: '2026-03-03T12:30:00Z' }),
            explanation(3, {
                status: 'approved',
                approved_text: 'Ok',
                whatsapp_sent_at: '2026-03-02T13:01:00Z',
                whatsapp_channel_mode: 'session_24h',
            }),
        ],
    });
    for (const id of [1, 2]) {
        assert.equal(item(id).querySelectorAll('button').length, 0);
        assert.equal(Boolean($('[data-review-form]', item(id))), false);
        assert.equal(Boolean($('textarea', item(id))), false);
    }
    assert.equal(text('[data-explanation-status]', item(1)), 'Enviada');
    assert.match(item(1).textContent, /Texto enviado ao cliente\./);
    assert.match(item(1).textContent, /Aprovada em 02\/03\/2026,? 10:00/);
    assert.equal(text('[data-portal-visible]', item(1)), 'Visível no Portal');
    assert.equal(
        text('[data-whatsapp-mode]', item(1)),
        'WhatsApp enviado · Via modelo utilitário (atualizacao_portal)',
    );
    assert.equal(text('[data-explanation-status]', item(2)), 'Rejeitada');
    assert.match(item(2).textContent, /Rejeitada em 03\/03\/2026,? 09:30/);
    assert.equal(text('[data-whatsapp-mode]', item(3)), 'WhatsApp enviado · Via janela 24h');
});

await test('portal: approved explanations render verbatim with civil dates, without internals', async () => {
    installDom();
    const explanations = [
        {
            id: 1,
            source_kind: 'publication',
            act_kind: 'sentenca',
            act_kind_label: 'Sentença',
            act_date: '2026-01-01',
            explanation: 'O juiz decidiu o seu processo.\nVamos analisar os próximos passos.',
            approved_at: '2026-01-02T12:00:00Z',
        },
    ];
    await mount(h(PortalActExplanations, { explanations }));
    assert.equal(text('#portal-act-explanations'), 'O que aconteceu no seu processo');
    const card = $('[data-portal-explanation="1"]');
    assert.match(card.textContent, /Sentença/);
    assert.equal(text('time', card), '01/01/2026');
    assert.equal(
        text('p.whitespace-pre-wrap', card),
        'O juiz decidiu o seu processo.\nVamos analisar os próximos passos.',
    );
    assert.match(card.textContent, /Explicação revisada e aprovada pela equipe do escritório\./);
    assert.doesNotMatch(document.body.textContent, /Rascunho|Guarda numérica|gemini|Modelo determinístico/);
});

await test('portal: hidden when there are no approved explanations', async () => {
    installDom();
    await mount(h(PortalActExplanations, { explanations: [] }));
    assert.equal(Boolean($('#portal-act-explanations')), false);
    installDom();
    await mount(h(PortalActExplanations, {}));
    assert.equal(document.body.textContent.trim(), '');
});
