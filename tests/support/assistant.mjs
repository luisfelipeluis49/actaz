// Mounts the assistant's parts inside its provider, with the small server answering `fetch`.
import { createAgentServer } from './agent-server.fixture.mjs';
import { bundle } from './bundle.mjs';
import { act, installDom, mount } from './dom.mjs';
import { setPage } from './inertia-stub.mjs';

/** `name` keeps the output of each test file apart. */
export const bundleAssistant = (name) =>
    bundle('tests/support/assistant-entry.mjs', name, { '@inertiajs/react': 'tests/support/inertia-stub.mjs' });

/** The person has the assistant when the sidebar has its link. */
export const SECTIONS = [{ label: 'Geral', items: [{ label: 'Assistente', href: '/erp/juridico/agentes' }] }];

const mounted = [];

/** A fresh window and server. `views` draws what goes inside the provider. */
export async function start(parts, views, { url = '/erp', props = {}, runs = [], open = false, media } = {}) {
    installDom({ media });
    setPage({ url, props });
    window.localStorage.setItem('actaz:assistant', JSON.stringify({ open, ai: true }));
    const server = createAgentServer({ runs });
    globalThis.fetch = server.fetch;
    const React = await import('react');
    const tree = () => React.createElement(parts.AssistantProvider, { sections: SECTIONS }, ...views());
    const view = await mount(tree());
    mounted.push(view);
    return { ...view, server, redraw: () => view.rerender(tree()) };
}

/** A running task polls, which would keep the test process alive. */
export async function unmountAll() {
    for (const view of mounted.splice(0)) await view.unmount();
}

export const settle = (ms = 20) => act(() => new Promise((done) => setTimeout(done, ms)));

/** Waits for something to be true. Never hands a node to an assertion. */
export async function until(condition, what, ms = 4000) {
    for (let waited = 0; waited < ms; waited += 20) {
        if (condition()) return;
        await settle();
    }
    throw new Error(`gave up waiting for ${what}`);
}

export const $ = (selector) => document.querySelector(selector);
export const $$ = (selector) => [...document.querySelectorAll(selector)];
export const buttonNamed = (words, root = document) =>
    [...root.querySelectorAll('button')].find(
        (one) => (one.getAttribute('aria-label') ?? one.textContent.trim()) === words,
    );
export const click = (element) => act(() => element.click());

/** Types as a person does, so React hears it. */
export function type(field, words) {
    return act(() => {
        /* Through the prototype's setter: React ignores a value it saw being set. */
        Reflect.set(Object.getPrototypeOf(field), 'value', words, field);
        field.dispatchEvent(new window.Event('input', { bubbles: true }));
        field.dispatchEvent(new window.Event('change', { bubbles: true }));
    });
}
