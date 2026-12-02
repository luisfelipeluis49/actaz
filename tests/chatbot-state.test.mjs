import assert from 'node:assert/strict';
import { test } from 'node:test';

import { initialChatState, transitionChat } from '../resources/js/components/site/chatbot-state.js';

test('triage records name, email, subject and description in order', () => {
    let state = transitionChat(initialChatState, { type: 'start-triage' });
    for (const value of ['Ana Silva', 'ana@example.com', 'Contrato', 'Preciso de ajuda']) {
        state = transitionChat(state, { type: 'answer', value });
    }
    assert.equal(state.phase, 'ready');
    assert.deepEqual(state.values, {
        name: 'Ana Silva',
        email: 'ana@example.com',
        subject: 'Contrato',
        description: 'Preciso de ajuda',
    });
});

test('submission completes only a ready triage', () => {
    const ready = { ...initialChatState, phase: 'ready' };
    assert.equal(transitionChat(ready, { type: 'submitted' }).phase, 'complete');
    assert.equal(transitionChat(initialChatState, { type: 'submitted' }).phase, 'faq');
});
