// The button beside an agreed fee that says CBS and IBS are inside it (#459).
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { act, installDom, mount } from './support/dom.mjs';
import { setPage } from './support/inertia-stub.mjs';

installDom();
const React = await import('react');
const alias = { '@inertiajs/react': 'tests/support/inertia-stub.mjs' };
const load = (path, name) => bundle(`resources/js/components/${path}`, name, alias);
const { AgreedFeeInfo } = await load('finance/AgreedFeeInfo.tsx', 'ui-agreed-fee-info');
const { default: BillingConfig } = await bundle(
    'resources/js/pages/Erp/Timesheets/BillingConfig.tsx',
    'ui-agreed-fee-billing',
    alias,
);
const { FeeFields } = await load('crm/proposals/FeeFields.tsx', 'ui-agreed-fee-proposal');

const LABEL = 'CBS e IBS no valor combinado';
const spaces = (text) => text.replaceAll('\u00a0', ' ');

function render(element, notice) {
    installDom();
    setPage({ url: '/erp', props: { fee_tax_notice: notice } });
    return mount(element);
}

const buttons = (view) => [...view.container.querySelectorAll(`button[aria-label="${LABEL}"]`)];

async function opened(notice) {
    const view = await render(React.createElement(AgreedFeeInfo), notice);
    const [button] = buttons(view);
    assert.equal(button.getAttribute('aria-expanded'), 'false');
    await act(() => button.click());
    assert.equal(button.getAttribute('aria-expanded'), 'true');
    return { view, button, panel: view.container.querySelector('[role="dialog"]') };
}

await test('the example comes from the server, and Escape closes it on the button', async () => {
    const { view, button, panel } = await opened({ fee_cents: '100000', tax_cents: '6527' });
    assert.equal(panel.getAttribute('aria-label'), LABEL);
    assert.equal(
        spaces(panel.textContent),
        'O valor combinado já inclui CBS e IBS. Leve isso em conta ao definir o preço. Em R$ 1.000,00, cerca de R$ 65,27 são desses impostos.',
    );
    await act(() => panel.dispatchEvent(new window.KeyboardEvent('keydown', { key: 'Escape', bubbles: true })));
    assert.equal(Boolean(view.container.querySelector('[role="dialog"]')), false);
    assert.equal(document.activeElement === button, true);
    await view.unmount();
});

await test('without the answers of the firm the text has no number', async () => {
    for (const notice of [null, undefined]) {
        const { view, panel } = await opened(notice);
        assert.match(panel.textContent, /já inclui CBS e IBS/);
        assert.equal(/\d/.test(panel.textContent), false);
        await view.unmount();
    }
});

const FEE = {
    fixed_cents: null,
    claim_cents: null,
    percentage_bps: null,
    benefit_cents: null,
    sucumbencia_cents: null,
    units: null,
    pro_bono: false,
    success_in_money: null,
    family_without_economic_content: false,
};

await test('in a proposal only the agreed amount has the button, outside its label', async () => {
    const expected = { fixo: 1, por_hora: 1, mensal_partido: 1, hibrido: 1, exito: 0, percentual_sobre_valor_causa: 0 };
    for (const [mode, count] of Object.entries(expected)) {
        const view = await render(
            React.createElement(FeeFields, { fee: { ...FEE, mode }, onChange: () => {}, area: 'civel' }),
        );
        const found = buttons(view);
        assert.equal(found.length, count, mode);
        assert.equal(
            found.some((button) => button.closest('label')),
            false,
        );
        await view.unmount();
    }
});

await test('the billing of a case has the button beside each contracted rate', async () => {
    const bands = [
        { id: 1, code: 'socio', name: 'Sócio' },
        { id: 2, code: 'associado', name: 'Associado' },
    ];
    const props = { firm: { name: 'Escritório' }, legal_case: { id: 4, title: 'Caso' }, config: null, overrides: [] };
    const view = await render(React.createElement(BillingConfig, { ...props, bands, warning: false }));
    const labels = buttons(view).map((button) => button.parentElement.parentElement.querySelector('label').textContent);
    assert.deepEqual(labels, ['Tarifa blended (centavos por hora)', 'Sócio', 'Associado']);
    await view.unmount();
});
