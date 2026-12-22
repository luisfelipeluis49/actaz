// CSS-only glass material (#207, #379): GlassSurface contract, accessibility fallbacks in CSS,
// and the rule that the vendored Liquid Glass kit is the only WebGL engine.
import assert from 'node:assert/strict';
import { readdirSync, readFileSync, statSync } from 'node:fs';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';

import { bundle } from './support/bundle.mjs';
import { installDom, mount } from './support/dom.mjs';

const root = fileURLToPath(new URL('../', import.meta.url));
const css = readFileSync(`${root}resources/css/app.css`, 'utf8');

async function renderSurface(props = {}) {
    installDom();
    const React = await import('react');
    const ui = await bundle('resources/js/components/ui/index.ts', 'ui-glass');
    const view = await mount(React.createElement(ui.GlassSurface, { 'aria-label': 'Barra', ...props }, 'x'));
    return view.container.querySelector('[aria-label="Barra"]');
}

await test('GlassSurface is a CSS material: data-glass level, css mode, no canvas', async () => {
    const surface = await renderSurface({ level: 'frosted', radius: 16 });
    assert.equal(surface.getAttribute('data-glass'), 'frosted');
    assert.equal(surface.getAttribute('data-glass-mode'), 'css');
    assert.match(surface.className, /\bax-glass\b/);
    assert.equal(surface.querySelector('canvas'), null, 'no WebGL canvas');
    assert.equal(surface.getAttribute('radius'), null, 'radius is not forwarded to the DOM');
});

await test('GlassSurface honours level and the element it renders as', async () => {
    const clear = await renderSurface({ level: 'clear', as: 'section' });
    assert.equal(clear.tagName, 'SECTION');
    assert.equal(clear.getAttribute('data-glass'), 'clear');
    const none = await renderSurface({ level: 'none' });
    assert.equal(none.getAttribute('data-glass-mode'), 'solid', 'level none is an opaque surface');
});

await test('the CSS carries every accessibility fallback as media queries', () => {
    for (const query of [
        '(prefers-reduced-transparency: reduce)',
        '(prefers-contrast: more)',
        '(forced-colors: active)',
        '(prefers-reduced-motion: reduce)',
    ]) {
        assert.ok(css.includes(`@media ${query}`), query);
    }
    assert.ok(css.includes('@supports not ((backdrop-filter: blur(1px))'), 'no-backdrop-filter fallback');
    assert.match(css, /forced-colors: active\) \{\s*\.ax-glass[^{]*\{\s*background-color: Canvas;/);
    assert.match(css, /\.ax-glass:not\(dialog\) \{\s*position: relative;/, 'modals keep the UA position: fixed');
    assert.doesNotMatch(css, /\.ax-glass \{[^}]*position:/);
});

await test('the glass material is the approved liquid look: sheen, blur, saturate, rim and hairline', () => {
    assert.match(css, /linear-gradient\(\s*180deg,\s*rgb\(255 255 255 \/ var\(--ax-glass-sheen-top\)\)/);
    assert.match(css, /--ax-glass-sheen-top: 0\.62;/);
    assert.match(css, /--ax-glass-sheen-bottom: 0\.2;/);
    assert.match(css, /--ax-glass-rim: rgb\(255 255 255 \/ 0\.9\);/);
    assert.match(css, /inset 0 1px 0 var\(--ax-glass-rim\)/);
    assert.match(css, /--ax-glass-blur-frosted: 14px;/);
    assert.match(css, /--ax-glass-saturate: 1\.8;/);
});

function sourceFiles(dir, found = []) {
    for (const name of readdirSync(dir)) {
        const path = `${dir}/${name}`;
        if (statSync(path).isDirectory()) sourceFiles(path, found);
        else if (/\.(tsx?|mjs|css)$/.test(name)) found.push(path);
    }
    return found;
}

await test('nothing imports the retired home-grown WebGL glass (lib/liquid-glass)', () => {
    const offenders = [...sourceFiles(`${root}resources`), ...sourceFiles(`${root}tests`)]
        .filter((path) => !path.endsWith('ui-liquid-glass.test.mjs'))
        .filter((path) => readFileSync(path, 'utf8').includes('lib/liquid-glass'));
    assert.deepEqual(offenders, []);
    assert.throws(() => statSync(`${root}resources/js/lib/liquid-glass`));
    assert.doesNotMatch(css, /ax-glass-canvas/);
});

await test("the kit's own style declares the order of the layers before it uses one", () => {
    // React places it ahead of app.css: naming `components` first would make every pill lose to the reset.
    const kit = readFileSync(`${root}resources/js/components/liquid-glass/glass-layer.tsx`, 'utf8');
    const style = kit.slice(kit.indexOf('export const GLASS_CSS'));
    const order = style.indexOf('@layer properties,theme,base,components,utilities;');
    assert.ok(order > 0 && order < style.indexOf('@layer components{'));
});

await test('THIRD_PARTY_NOTICES records the vendored kit and its MIT license', () => {
    const notices = readFileSync(`${root}THIRD_PARTY_NOTICES`, 'utf8');
    assert.ok(notices.includes('bilalgursen/liquid-glass'));
    assert.ok(notices.includes('v3.4.12'));
    assert.ok(notices.includes('MIT License'));
});
