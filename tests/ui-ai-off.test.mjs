// What the screens say while the AI is off (#519): each reason in its own words, and a link only when the server
// sends one.
import assert from 'node:assert/strict';
import { after, test } from 'node:test';

import { $, bundleAssistant, start, unmountAll } from './support/assistant.mjs';
import { installDom } from './support/dom.mjs';

installDom();
const React = await import('react');
const parts = await bundleAssistant('ui-ai-off');

after(unmountAll);

const SETTINGS = '/adm/site-identity';

/** The notice as it stands on a page that was told `off`. */
async function notice(off) {
    await unmountAll();
    await start(parts, () => [React.createElement(parts.NotConfigured, { key: 'off', off })]);
    const box = $('[data-assistant="off"]');
    return { words: box.textContent, link: box.querySelector('a')?.getAttribute('href') ?? null };
}

await test('what the server lacks is named, with whom to ask and no link', async () => {
    for (const [reason, missing] of [
        ['server_key', /chave da API do Google Gemini/],
        ['server_terms', /conta da API do Google Gemini é paga/],
    ]) {
        const { words, link } = await notice({ reason, href: null });
        assert.match(words, missing);
        assert.match(words, /quem cuida da instalação/);
        assert.equal(link, null);
    }
});

await test('what the firm lacks links to the page for those who may open it', async () => {
    for (const reason of ['switched_off', 'not_accepted']) {
        const mine = await notice({ reason, href: SETTINGS });
        assert.equal(mine.link, SETTINGS);
        assert.doesNotMatch(mine.words, /Peça a um administrador/);
        const other = await notice({ reason, href: null });
        assert.equal(other.link, null);
        assert.match(other.words, /Peça a um administrador do escritório/);
    }
});

await test('before the server has said why, nothing is guessed', async () => {
    const { words, link } = await notice(null);
    assert.match(words, /não está disponível agora/);
    assert.equal(link, null);
});
