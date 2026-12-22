// Theme preference persistence and light/dark switching (resources/js/lib/theme.ts, #207).
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { runInNewContext } from 'node:vm';

import { bundle } from './support/bundle.mjs';
import { installDom, mount, act } from './support/dom.mjs';

const theme = await bundle('resources/js/lib/theme.ts', 'theme');

function memoryStorage(initial = {}) {
    const data = new Map(Object.entries(initial));
    return {
        getItem: (key) => (data.has(key) ? data.get(key) : null),
        setItem: (key, value) => data.set(key, String(value)),
        removeItem: (key) => data.delete(key),
        data,
    };
}

function fakeMedia(dark) {
    const listeners = new Set();
    const list = {
        matches: dark,
        addEventListener: (_type, listener) => listeners.add(listener),
        removeEventListener: (_type, listener) => listeners.delete(listener),
    };
    return {
        matchMedia: () => list,
        flip(next) {
            list.matches = next;
            listeners.forEach((listener) => listener({ matches: next }));
        },
        listeners,
    };
}

await test('the stored preference round-trips and "system" clears it', () => {
    const storage = memoryStorage();
    assert.equal(theme.readThemePreference(storage), 'system');
    theme.writeThemePreference('dark', storage);
    assert.equal(storage.data.get(theme.THEME_STORAGE_KEY), 'dark');
    assert.equal(theme.readThemePreference(storage), 'dark');
    theme.writeThemePreference('system', storage);
    assert.equal(storage.data.has(theme.THEME_STORAGE_KEY), false);
    assert.equal(theme.readThemePreference(storage), 'system');
});

await test('invalid values and blocked storage fall back to system', () => {
    assert.equal(theme.readThemePreference(memoryStorage({ 'actaz:theme': 'sepia' })), 'system');
    const blocked = {
        getItem: () => {
            throw new Error('SecurityError');
        },
        setItem: () => {
            throw new Error('QuotaExceeded');
        },
        removeItem() {},
    };
    assert.equal(theme.readThemePreference(blocked), 'system');
    assert.doesNotThrow(() => theme.writeThemePreference('dark', blocked));
});

await test('resolveTheme follows the OS only for system', () => {
    assert.equal(theme.resolveTheme('system', true), 'dark');
    assert.equal(theme.resolveTheme('system', false), 'light');
    assert.equal(theme.resolveTheme('light', true), 'light');
    assert.equal(theme.resolveTheme('dark', false), 'dark');
});

await test('watchSystemTheme reports OS changes and unsubscribes', () => {
    const media = fakeMedia(false);
    const seen = [];
    const stop = theme.watchSystemTheme((dark) => seen.push(dark), media.matchMedia);
    assert.equal(theme.systemPrefersDark(media.matchMedia), false);
    media.flip(true);
    stop();
    media.flip(false);
    assert.deepEqual(seen, [true]);
    assert.equal(media.listeners.size, 0);
});

await test('applyTheme and clearTheme write and remove the root attributes', () => {
    const window = installDom();
    const root = window.document.documentElement;
    theme.applyTheme(root, 'system', 'dark');
    assert.equal(root.getAttribute('data-theme'), 'dark');
    assert.equal(root.getAttribute('data-theme-preference'), 'system');
    theme.clearTheme(root);
    assert.equal(root.hasAttribute('data-theme'), false);
});

await test('the no-FOUC script in app.html uses the same key and attributes, and skips Site pages', () => {
    const html = readFileSync(new URL('../resources/views/app.html', import.meta.url), 'utf8');
    // Site/* (tenant sites) and Marketing/* (#210) keep their fixed light palette: no theme script.
    assert.match(
        html,
        /\{% if page\.component is not startingwith\("Site\/"\) and page\.component is not startingwith\("Marketing\/"\) %\}/,
    );
    assert.ok(html.includes(`'${theme.THEME_STORAGE_KEY}'`));
    assert.ok(html.includes(`'${theme.THEME_ATTRIBUTE}'`));
    assert.ok(html.includes(`'${theme.THEME_PREFERENCE_ATTRIBUTE}'`));
    assert.ok(html.includes(theme.DARK_SCHEME_QUERY));
    assert.ok(!html.includes('name="color-scheme"'), 'a global color-scheme meta would restyle Site pages');
    const script = html.slice(html.indexOf('<script>'), html.indexOf('</script>'));
    assert.ok(!/\{\{|\{%|\{#/.test(script), 'template delimiters inside the inline script');
});

await test('the no-FOUC script resolves the stored and system preferences', () => {
    const html = readFileSync(new URL('../resources/views/app.html', import.meta.url), 'utf8');
    const source = html.slice(html.indexOf('<script>') + 8, html.indexOf('</script>'));
    for (const [stored, dark, expected] of [
        ['dark', false, 'dark'],
        ['light', true, 'light'],
        [null, true, 'dark'],
        [null, false, 'light'],
    ]) {
        const window = installDom({ media: { '(prefers-color-scheme: dark)': dark } });
        if (stored) window.localStorage.setItem('actaz:theme', stored);
        runInNewContext(source, { window, document: window.document });
        assert.equal(window.document.documentElement.getAttribute('data-theme'), expected);
        assert.equal(window.document.documentElement.getAttribute('data-theme-preference'), stored ?? 'system');
    }
});

await test('viewport color-scheme and background switch only under the new shell', () => {
    const css = readFileSync(new URL('../resources/css/app.css', import.meta.url), 'utf8');
    const rules = [...css.matchAll(/^(:root\[data-theme[^{]*)\{[^}]*color-scheme:/gm)].map((match) => match[1].trim());
    assert.deepEqual(rules, [':root[data-theme]:has([data-ui-app])', ":root[data-theme='dark']:has([data-ui-app])"]);
    assert.ok(!css.includes('#app:empty'), 'unmigrated pages must not flash dark before mount');
});

await test('ThemeProvider + ThemeToggle switch, persist and clean up the theme', async () => {
    const window = installDom({ media: { '(prefers-color-scheme: dark)': false } });
    const React = await import('react');
    const ui = await bundle('resources/js/components/ui/index.ts', 'ui-theme');
    const view = await mount(React.createElement(ui.ThemeProvider, null, React.createElement(ui.ThemeToggle)));
    const root = window.document.documentElement;
    assert.equal(root.getAttribute('data-theme'), 'light');
    const group = view.container.querySelector('[role="group"]');
    assert.equal(group.getAttribute('aria-label'), 'Tema');
    const buttons = [...group.querySelectorAll('button')];
    assert.deepEqual(
        buttons.map((b) => b.textContent),
        ['Claro', 'Escuro', 'Sistema'],
    );
    assert.equal(buttons[2].getAttribute('aria-pressed'), 'true');
    await act(() => buttons[1].click());
    assert.equal(root.getAttribute('data-theme'), 'dark');
    assert.equal(buttons[1].getAttribute('aria-pressed'), 'true');
    assert.equal(window.localStorage.getItem('actaz:theme'), 'dark');
    /* A panel that was open as the shell went is still folding away. */
    document.body.append(Object.assign(document.createElement('div'), { className: 'ax-exit-layer' }));
    document.querySelector('.ax-exit-layer').dataset.uiApp = '';
    await view.unmount();
    assert.equal(root.hasAttribute('data-theme'), false, 'leaving the app shell clears the theme');
});
