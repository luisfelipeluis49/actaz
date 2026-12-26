// The message of a save waits in the session for the page that follows, so what the page asks by itself comes after it.
import assert from 'node:assert/strict';
import { mock, test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { installDom } from './support/dom.mjs';

installDom();
const alias = { '@inertiajs/react': 'tests/support/inertia-stub.mjs' };
const { assistantApi } = await bundle('resources/js/components/assistant/api.ts', 'after-visits', alias);

const asked = [];
globalThis.fetch = async (url, { method }) => {
    asked.push(`${method} ${url.replace('/erp/juridico/agentes', '')}`);
    return { ok: true, json: async () => ({}) };
};
const visit = (name) => document.dispatchEvent(new window.CustomEvent(`inertia:${name}`));
const turn = () => new Promise((resolve) => setImmediate(resolve));

await test('the panel is read at once when nothing is being saved', async () => {
    await assistantApi.panel();
    assert.deepEqual(asked.splice(0), ['GET /painel']);
});

await test('during a save the panel waits for its answer; what a person asks does not', async () => {
    visit('start');
    visit('start');
    const read = Promise.all([assistantApi.panel(), assistantApi.run(7)]);
    await assistantApi.ask({ prompt: 'Resuma' });
    assert.deepEqual(asked.splice(0), ['POST ']);
    visit('finish');
    await turn();
    assert.deepEqual(asked, [], 'one of the two visits still runs');
    visit('finish');
    await read;
    assert.deepEqual(asked.splice(0), ['GET /painel', 'GET /runs/7']);
});

await test('a visit that never ends does not hold the panel for ever', async () => {
    mock.timers.enable({ apis: ['setTimeout'] });
    visit('start');
    const read = assistantApi.panel();
    mock.timers.tick(4_999);
    await turn();
    assert.deepEqual(asked, []);
    mock.timers.tick(1);
    await read;
    mock.timers.reset();
    assert.deepEqual(asked.splice(0), ['GET /painel']);
});
