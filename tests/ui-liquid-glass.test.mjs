// Liquid-glass capability resolution, accessibility fallbacks and the shared WebGL2 budget (#207).
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { installDom, mount } from './support/dom.mjs';

const glass = await bundle('resources/js/lib/liquid-glass/index.ts', 'liquid-glass');

const capable = {
    reducedTransparency: false,
    moreContrast: false,
    forcedColors: false,
    reducedMotion: false,
    webgl2: true,
    backdropFilter: true,
};

await test('a capable browser gets WebGL2 glass with the pointer light', () => {
    assert.deepEqual(glass.resolveGlassMode('frosted', capable), { mode: 'webgl', animate: true, reason: 'webgl2' });
});

await test('each accessibility preference and missing feature resolves to its fallback', () => {
    const cases = [
        { overrides: { reducedTransparency: true }, mode: 'solid', reason: 'reduced-transparency' },
        { overrides: { moreContrast: true }, mode: 'solid-contrast', reason: 'prefers-contrast' },
        { overrides: { forcedColors: true }, mode: 'solid-contrast', reason: 'forced-colors' },
        { overrides: { webgl2: false }, mode: 'css', reason: 'no-webgl2' },
        { overrides: { webglDisabled: true }, mode: 'css', reason: 'webgl-disabled' },
        { overrides: { backdropFilter: false }, mode: 'solid', reason: 'no-backdrop-filter' },
    ];
    for (const { overrides, mode, reason } of cases) {
        const result = glass.resolveGlassMode('clear', { ...capable, ...overrides });
        assert.equal(result.mode, mode, reason);
        assert.equal(result.reason, reason);
        assert.equal(result.animate, false, `${reason} must not animate`);
    }
});

await test('reduced motion keeps WebGL2 glass but never animates it', () => {
    assert.deepEqual(glass.resolveGlassMode('frosted', { ...capable, reducedMotion: true }), {
        mode: 'webgl',
        animate: false,
        reason: 'webgl2',
    });
});

await test('forced colors outrank every other input, and level none is always solid', () => {
    const everything = { ...capable, reducedTransparency: true, moreContrast: true, forcedColors: true };
    assert.equal(glass.resolveGlassMode('frosted', everything).reason, 'forced-colors');
    assert.equal(glass.resolveGlassMode('none', capable).mode, 'solid');
});

await test('the SSR default is static CSS glass', () => {
    assert.deepEqual(glass.resolveGlassMode('frosted', glass.SSR_GLASS_ENVIRONMENT), {
        mode: 'css',
        animate: false,
        reason: 'no-webgl2',
    });
});

await test('readGlassEnvironment maps each media query', () => {
    const media = new Set([glass.GLASS_MEDIA_QUERIES.reducedTransparency, glass.GLASS_MEDIA_QUERIES.reducedMotion]);
    const win = {
        matchMedia: (query) => ({ matches: media.has(query) }),
        CSS: { supports: (property) => property === '-webkit-backdrop-filter' },
    };
    assert.deepEqual(glass.readGlassEnvironment(win, true), {
        reducedTransparency: true,
        moreContrast: false,
        forcedColors: false,
        reducedMotion: true,
        webgl2: true,
        backdropFilter: true,
        webglDisabled: false,
    });
});

await test('the CSS carries the same fallbacks as media queries', () => {
    const css = readFileSync(new URL('../resources/css/app.css', import.meta.url), 'utf8');
    for (const query of Object.values(glass.GLASS_MEDIA_QUERIES)) assert.ok(css.includes(`@media ${query}`), query);
    assert.ok(css.includes('@supports not ((backdrop-filter: blur(1px))'), 'no-backdrop-filter fallback');
    assert.match(css, /forced-colors: active\) \{\s*\.ax-glass[^{]*\{\s*background-color: Canvas;/);
    assert.match(css, /\.ax-glass:not\(dialog\) \{\s*position: relative;/, 'modals keep the UA position: fixed');
    assert.doesNotMatch(css, /\.ax-glass \{[^}]*position:/);
});

await test('the budget hands out at most MAX_WEBGL_SURFACES slots and reuses released ones', () => {
    const budget = new glass.SurfaceBudget(2);
    const a = budget.take();
    const b = budget.take();
    assert.equal(budget.take(), null);
    budget.give(a);
    assert.notEqual(budget.take(), null);
    assert.ok(b !== null);
    assert.equal(glass.MAX_WEBGL_SURFACES, 6);
});

function fakeGl(calls = []) {
    const known = {
        COMPILE_STATUS: 1,
        LINK_STATUS: 2,
        VERTEX_SHADER: 3,
        FRAGMENT_SHADER: 4,
        getUniformLocation: (_program, name) => name,
        uniform1f: (name, value) => calls.push([name, value]),
    };
    return new Proxy(known, { get: (target, prop) => (prop in target ? target[prop] : () => ({})) });
}

function fakeCanvasFactory(contexts, calls = []) {
    const made = [];
    const factory = () => {
        const listeners = {};
        const canvas = {
            width: 0,
            height: 0,
            getContext: (type) => (type === 'webgl2' && contexts ? fakeGl(calls) : null),
            addEventListener: (type, listener) => (listeners[type] = listener),
            lose: () => listeners.webglcontextlost?.({ preventDefault() {} }),
        };
        made.push(canvas);
        return canvas;
    };
    return { factory, made };
}

await test('no WebGL2 means no slot: surfaces stay on CSS glass', () => {
    const { factory } = fakeCanvasFactory(false);
    const manager = new glass.GlassManager(factory);
    assert.equal(manager.available(), false);
    assert.equal(manager.acquire(), null);
});

await test('one shared WebGL2 context serves every surface, within the budget', () => {
    const { factory, made } = fakeCanvasFactory(true);
    const manager = new glass.GlassManager(factory, 3);
    const slots = [manager.acquire(), manager.acquire(), manager.acquire()];
    assert.ok(slots.every(Boolean));
    assert.equal(manager.acquire(), null, 'the fourth surface is over budget');
    assert.equal(made.length, 1, 'only one canvas');
    assert.equal(manager.contextsCreated, 1, 'only one WebGL2 context');
    slots[0].release();
    slots[0].release();
    assert.equal(manager.budget.used, 2, 'double release is harmless');
    assert.ok(manager.acquire());
});

await test('a lost context drops every surface to CSS and notifies subscribers', () => {
    const { factory, made } = fakeCanvasFactory(true);
    const manager = new glass.GlassManager(factory);
    const slot = manager.acquire();
    let notified = 0;
    manager.subscribe(() => notified++);
    made[0].lose();
    assert.equal(notified, 1);
    assert.equal(manager.available(), false);
    assert.equal(manager.acquire(), null);
    assert.equal(slot.render({}, {}), false);
});

await test('a short surface drawn after a tall one is placed by the shared canvas height', () => {
    const calls = [];
    const { factory, made } = fakeCanvasFactory(true, calls);
    const manager = new glass.GlassManager(factory);
    const slot = manager.acquire();
    const target = () => ({ width: 0, height: 0, getContext: () => ({ clearRect() {}, drawImage() {} }) });
    const options = { devicePixelRatio: 1, radius: 12, strength: 0.6, dark: false, light: { x: 0, y: 0 } };
    assert.ok(slot.render(target(), { ...options, width: 240, height: 800 }));
    calls.length = 0;
    assert.ok(slot.render(target(), { ...options, width: 900, height: 60 }));
    assert.equal(made[0].height, 800, 'the shared canvas keeps its largest size');
    assert.deepEqual(
        calls.filter(([name]) => name === 'uCanvasHeight'),
        [['uCanvasHeight', 800]],
        'the shader flips gl_FragCoord by the canvas height, not the surface height',
    );
});

await test('getGlassManager is a singleton', () => {
    glass.setGlassManagerForTesting(null);
    assert.equal(glass.getGlassManager(), glass.getGlassManager());
});

async function renderSurface(media) {
    installDom({ media });
    const React = await import('react');
    const ui = await bundle('resources/js/components/ui/index.ts', 'ui-glass');
    const view = await mount(React.createElement(ui.GlassSurface, { level: 'frosted', 'aria-label': 'Barra' }, 'x'));
    return view.container.querySelector('[aria-label="Barra"]');
}

await test('GlassSurface renders the solid fallback for reduced transparency and contrast', async () => {
    const reduced = await renderSurface({ '(prefers-reduced-transparency: reduce)': true });
    assert.equal(reduced.getAttribute('data-glass'), 'frosted');
    assert.equal(reduced.getAttribute('data-glass-mode'), 'solid');
    const contrast = await renderSurface({ '(prefers-contrast: more)': true });
    assert.equal(contrast.getAttribute('data-glass-mode'), 'solid-contrast');
    const forced = await renderSurface({ '(forced-colors: active)': true });
    assert.equal(forced.getAttribute('data-glass-mode'), 'solid-contrast');
    assert.equal(forced.querySelector('canvas'), null, 'no WebGL canvas in a solid mode');
});

await test('THIRD_PARTY_NOTICES records the pinned upstream commit and MIT license', () => {
    const notices = readFileSync(new URL('../THIRD_PARTY_NOTICES', import.meta.url), 'utf8');
    assert.ok(notices.includes('bilalgursen/liquid-glass'));
    assert.ok(notices.includes('eb79ea775ff7f099145a2731c4468dc756337fbf'));
    assert.ok(notices.includes('MIT License'));
});
