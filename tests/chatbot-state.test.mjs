import assert from 'node:assert/strict';
import { test } from 'node:test';

import { initialChatState, transitionChat } from '../resources/js/components/site/chatbot-state.js';

await test('triage records name, email, subject and description in order', () => {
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

await test('submission completes only a ready triage', () => {
    const ready = { ...initialChatState, phase: 'ready' };
    assert.equal(transitionChat(ready, { type: 'submitted' }).phase, 'complete');
    assert.equal(transitionChat(initialChatState, { type: 'submitted' }).phase, 'faq');
});

// CED arts. 39, 44 and 46 and Prov. 205/2021, Anexo Único, “Chatbot”.
await test('the website chatbot keeps its triage notice visible and explains closed intake', async (t) => {
    const { Window } = await import('happy-dom');
    const { act, createElement } = await import('react');
    const browser = new Window({ url: 'https://example.test' });
    globalThis.window = browser;
    globalThis.document = browser.document;
    globalThis.IS_REACT_ACT_ENVIRONMENT = true;
    const { createRoot } = await import('react-dom/client');

    const vite = await startTestVite(t);

    const { default: WebsiteChatbot } = await vite.ssrLoadModule('/resources/js/components/site/WebsiteChatbot.tsx');
    const { siteIdentityText } = await vite.ssrLoadModule('/resources/js/i18n/siteIdentity.ts');
    const { document } = browser;
    const root = createRoot(document.body);
    t.after(async () => {
        await act(async () => root.unmount());
        browser.close();
        delete globalThis.window;
        delete globalThis.document;
        delete globalThis.IS_REACT_ACT_ENVIRONMENT;
    });

    const identity = { name: 'Sociedade Exemplo', registrations: ['OAB/SP 1234'] };
    await act(async () => root.render(createElement(WebsiteChatbot, { identity })));
    await act(async () => document.querySelector('[aria-label="Abrir assistente"]').click());
    const notice = () => document.querySelector('#website-chatbot-notice').textContent.trim();

    assert.ok(document.querySelector('[role="log"]'));
    assert.equal(notice(), siteIdentityText.chatbotNotice);

    const handoff = Array.from(document.querySelectorAll('button')).find(
        (button) => button.textContent.trim() === 'Prefiro falar com a equipe',
    );
    await act(async () => handoff.click());
    assert.ok(document.querySelector('#chatbot-step'));
    assert.equal(notice(), siteIdentityText.chatbotNotice);

    await act(async () => root.render(createElement(WebsiteChatbot, { identity: null })));
    assert.equal(notice(), siteIdentityText.unavailable);
    assert.equal(document.querySelector('#chatbot-step'), null);
});

await test('the Privacy page links revocation email and phone with canonical URIs', async (t) => {
    const { createElement } = await import('react');
    const { renderToStaticMarkup } = await import('react-dom/server');
    const { App } = await import('@inertiajs/react');
    const vite = await startTestVite(t);

    const { default: Privacy } = await vite.ssrLoadModule('/resources/js/pages/Site/Privacy.tsx');
    const markup = renderToStaticMarkup(
        createElement(App, {
            initialComponent: Privacy,
            initialPage: {
                component: 'Site/Privacy',
                url: '/privacidade',
                props: {
                    controller: {
                        name: 'Sociedade Exemplo',
                        email: 'privacidade+lgpd@example.test',
                        phone: '+5511999876543',
                    },
                },
            },
        }),
    );
    assert.match(markup, /href="mailto:privacidade%2Blgpd@example\.test"/);
    assert.match(markup, /href="tel:\+5511999876543"/);
});

async function startTestVite(t) {
    const { createServer } = await import('vite');
    const vite = await createServer({
        configFile: false,
        server: { middlewareMode: true, watch: null, ws: false },
        oxc: { jsx: { runtime: 'automatic' } },
    });
    t.after(() => vite.close());
    return vite;
}
