// WCAG 2.2 AA contrast for the design-system tokens in resources/css/app.css (#207).
// Parses the CSS itself, so a token edit that breaks contrast fails here.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';

const css = readFileSync(new URL('../resources/css/app.css', import.meta.url), 'utf8');
const shader = readFileSync(new URL('../resources/js/lib/liquid-glass/shaders.ts', import.meta.url), 'utf8');

function shaderNumber(pattern) {
    const match = shader.match(pattern);
    assert.ok(match, `shaders.ts lacks ${pattern}`);
    return Number(match[1]);
}

// Peak white the WebGL2 optics add over text (top reflection + specular, away from the rim).
const HIGHLIGHT = shaderNumber(/TOP_GAIN = ([\d.]+)/) + shaderNumber(/SPEC_GAIN = ([\d.]+)/);
const DARK_DIM = shaderNumber(/DARK_DIM = ([\d.]+)/);
const STRENGTH = {
    'glass-frosted': shaderNumber(/FROSTED_STRENGTH = ([\d.]+)/),
    'glass-clear': shaderNumber(/CLEAR_STRENGTH = ([\d.]+)/),
};

function block(selector) {
    const start = css.indexOf(`${selector} {`);
    assert.notEqual(start, -1, `missing ${selector} block`);
    const body = css.slice(start, css.indexOf('}', start));
    const tokens = {};
    for (const [, name, value] of body.matchAll(/--ax-([\w-]+):\s*([^;]+);/g)) tokens[name] = value.trim();
    return tokens;
}

const light = block(':root');
const dark = { ...light, ...block(":root[data-theme='dark']") };
const themes = { light, dark };

function rgb(value) {
    const hex = value.match(/^#([0-9a-f]{6})$/i);
    if (hex) return [0, 2, 4].map((i) => parseInt(hex[1].slice(i, i + 2), 16)).concat(1);
    const rgba = value.match(/^rgba\((\d+),\s*(\d+),\s*(\d+),\s*([\d.]+)\)$/);
    assert.ok(rgba, `not a hex or rgba color: ${value}`);
    return rgba.slice(1).map(Number);
}

function over([r, g, b, a], [br, bg, bb]) {
    return [r * a + br * (1 - a), g * a + bg * (1 - a), b * a + bb * (1 - a), 1];
}

function luminance([r, g, b]) {
    const lin = (c) => ((c /= 255) <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4);
    return 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b);
}

export function contrast(a, b) {
    const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
    return (hi + 0.05) / (lo + 0.05);
}

const SURFACES = ['background', 'surface', 'surface-elevated', 'surface-subtle'];
const STATUS = ['success', 'warning', 'danger', 'info'];
const TONES = ['neutral', 'info', 'success', 'warning', 'danger', 'gold'];

function pairs() {
    const list = [];
    for (const s of SURFACES) {
        for (const text of ['foreground', 'foreground-muted', ...STATUS]) list.push([text, s, 4.5, 'text']);
        for (const ui of ['border-strong', 'ring', 'primary']) list.push([ui, s, 3, 'UI component']);
    }
    for (const fill of ['primary', 'accent', ...STATUS]) list.push([`${fill}-foreground`, fill, 4.5, 'filled control']);
    for (const tone of TONES) list.push([`${tone}-emphasis`, `${tone}-subtle`, 4.5, 'badge']);
    return list;
}

for (const [mode, tokens] of Object.entries(themes)) {
    await test(`${mode}: every semantic pair meets WCAG 2.2 AA`, () => {
        const failures = pairs()
            .map(([fg, bg, min, kind]) => ({ fg, bg, min, kind, ratio: contrast(rgb(tokens[fg]), rgb(tokens[bg])) }))
            .filter(({ ratio, min }) => ratio < min)
            .map(({ fg, bg, min, kind, ratio }) => `${kind} ${fg} on ${bg}: ${ratio.toFixed(2)} < ${min}`);
        assert.deepEqual(failures, []);
    });

    await test(`${mode}: text on glass stays AA over the worst-case backdrops, with the WebGL highlight, and on the solid fallback`, () => {
        const backdrops = [
            [0, 0, 0, 1],
            [255, 255, 255, 1],
            ...SURFACES.map((s) => rgb(tokens[s])),
            rgb(tokens.primary),
        ];
        const checks = [
            { level: 'glass-frosted', texts: ['foreground', 'foreground-muted'] },
            { level: 'glass-clear', texts: ['foreground'] },
        ];
        for (const { level, texts } of checks) {
            const glow = HIGHLIGHT * STRENGTH[level] * (mode === 'dark' ? DARK_DIM : 1);
            for (const backdrop of backdrops) {
                const tinted = over(rgb(tokens[level]), backdrop);
                for (const fill of [tinted, over([255, 255, 255, glow], tinted)]) {
                    for (const text of texts) {
                        const ratio = contrast(rgb(tokens[text]), fill);
                        const where = `${text} on ${level} over rgb(${backdrop.slice(0, 3).join(', ')})`;
                        assert.ok(ratio >= 4.5, `${where}: ${ratio.toFixed(2)}`);
                    }
                }
            }
        }
        for (const text of ['foreground', 'foreground-muted']) {
            assert.ok(contrast(rgb(tokens[text]), rgb(tokens['glass-solid'])) >= 4.5, `${text} on glass-solid`);
        }
    });
}

await test('light and dark define the same semantic color tokens', () => {
    const darkOnly = block(":root[data-theme='dark']");
    const colorNames = Object.keys(light).filter((name) => /^#|^rgba/.test(light[name]));
    assert.deepEqual(
        colorNames.filter((name) => !(name in darkOnly)),
        [],
    );
});

await test('the contrast math matches known WCAG reference values', () => {
    assert.equal(contrast([0, 0, 0, 1], [255, 255, 255, 1]).toFixed(1), '21.0');
    assert.equal(contrast([119, 119, 119, 1], [255, 255, 255, 1]).toFixed(2), '4.48');
});

await test('the institutional Site tokens are untouched', () => {
    for (const line of [
        '--color-navy: #1e2e45;',
        '--color-gold: #9a9162;',
        '--color-muted: #777777;',
        "--font-display: 'DM Serif Display'",
    ]) {
        assert.ok(css.includes(line), line);
    }
});
