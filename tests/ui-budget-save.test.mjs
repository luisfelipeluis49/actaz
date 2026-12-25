// The budget is saved or copied once at a time, says that it is saving, and shows each refusal beside its field.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { act, installDom, mount } from './support/dom.mjs';
import { setPage } from './support/inertia-stub.mjs';

installDom();
const React = await import('react');
const { default: Budget } = await bundle('resources/js/pages/Erp/Finance/Budget.tsx', 'ui-budget-save', {
    '@inertiajs/react': 'tests/support/inertia-stub.mjs',
});

const SAVE = '/erp/financeiro/orcamento';
const COPY = '/erp/financeiro/orcamento/copias';
const calls = () => globalThis.__INERTIA_CALLS__;
const options = () => globalThis.__INERTIA_FORM_OPTIONS__;

const PROPS = {
    firm: { name: 'Escritório' },
    year: 2027,
    lines: [],
    budgets: [{ id: 4, year: 2026 }],
    categories: [{ id: 1, name: 'Aluguel', nature: 'despesa', active: true }],
    can_manage: true,
    recognition: 'caixa',
    legal_form: 'sociedade',
    personal_expenses: '0',
};

async function render(errors) {
    installDom();
    setPage({ url: '/erp', props: { auth: { user: { id: 1, name: 'Ana' }, permissions: ['finance.manage'] } } });
    globalThis.__INERTIA_ERRORS__ = errors;
    globalThis.__INERTIA_FORM_ERRORS__ = undefined;
    return (await mount(React.createElement(Budget, PROPS))).container;
}

async function change(element, value) {
    await act(() => {
        Reflect.set(Object.getPrototypeOf(element), 'value', value, element);
        element.dispatchEvent(new window.Event('input', { bubbles: true }));
        element.dispatchEvent(new window.Event('change', { bubbles: true }));
    });
}
const button = (page, text) => [...page.querySelectorAll('button')].find((b) => b.textContent.startsWith(text));
const send = (form) => act(() => form.dispatchEvent(new window.Event('submit', { bubbles: true, cancelable: true })));
const finish = () => act(() => options().onFinish());
const described = (element) =>
    (element.getAttribute('aria-describedby') ?? '')
        .split(' ')
        .map((id) => document.getElementById(id)?.textContent ?? '')
        .join(' ');

await test('a second save or a copy waits for the save that is running', async () => {
    const page = await render();
    const grid = document.getElementById('budget-1:1').closest('form');
    const copy = button(page, 'Copiar').closest('form');
    await send(grid);
    await send(grid);
    await send(copy);
    assert.deepEqual(
        calls().map(([method, url]) => [method, url]),
        [['post', SAVE]],
    );
    assert.equal(button(page, 'Copiar').disabled, true);
    await finish();
    assert.equal(button(page, 'Copiar').disabled, false);
    await send(copy);
    await send(grid);
    assert.deepEqual(calls().at(-1).slice(0, 2), ['post', COPY]);
    assert.equal(calls().length, 2);
    assert.equal(button(page, 'Salvar orçamento').disabled, true);
});

await test('a button says that it is saving', async () => {
    globalThis.__INERTIA_PROCESSING__ = true;
    const page = await render();
    assert.equal(button(page, 'Salvar orçamento').getAttribute('aria-busy'), 'true');
    assert.match(button(page, 'Salvar orçamento').textContent, /Salvando/);
    assert.match(button(page, 'Copiar').textContent, /Copiando/);
    globalThis.__INERTIA_PROCESSING__ = false;
});

await test('a value the server refuses is told at its cell, with what was typed kept', async () => {
    const page = await render({ 'lines.1.planned_cents': 'Valor alto demais.', year: 'Informe um ano.' });
    const february = document.getElementById('budget-1:2');
    await change(february, '999,00');
    await send(february.closest('form'));
    assert.equal(february.value, '999,00');
    assert.equal(february.getAttribute('aria-invalid'), 'true');
    assert.equal(described(february), 'Valor alto demais.');
    assert.equal(document.getElementById('budget-1:1').getAttribute('aria-invalid'), null);
    assert.match(page.textContent, /O orçamento não foi salvo\. Corrija os campos marcados\. Informe um ano\./);
    await change(february, '99,00');
    assert.equal(february.getAttribute('aria-invalid'), null, 'the refusal was about the other text');
});

await test('a server that cannot be reached is told under the grid', async () => {
    const page = await render();
    await send(document.getElementById('budget-1:1').closest('form'));
    await act(() => {
        assert.equal(options().onNetworkError(), false);
    });
    await finish();
    assert.match(page.textContent, /O orçamento não foi salvo\. Não foi possível falar com o servidor/);
});

await test('a refused copy shows each message beside its field', async () => {
    const page = await render({
        to_year: 'Esse ano já tem um orçamento. Escolha outro ano.',
        adjustment_bps: 'Informe um ajuste entre -100% e 1.000%.',
    });
    const form = button(page, 'Copiar').closest('form');
    const [toYear, adjustment] = ['to_year', 'adjustment_percent'].map((name) => form.querySelector(`[name=${name}]`));
    await change(adjustment, '2000');
    await send(form);
    assert.equal(toYear.value, '2027');
    assert.equal(adjustment.value, '2000');
    assert.match(described(toYear), /já tem um orçamento/);
    assert.match(described(adjustment), /entre -100% e 1\.000%/);
});
