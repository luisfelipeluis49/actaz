// Finanças (#438): what the forecast says about late titles, also when its period has no rows.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { installDom, mount } from './support/dom.mjs';
import { ALIAS, signIn } from './support/finance.mjs';

installDom();
const React = await import('react');
const { Forecast } = await bundle(
    'resources/js/components/finance/part-b/overview/Forecast.tsx',
    'finance-overview',
    ALIAS,
);

const side = (older) => ({ older_count: older, overdue_cents: older ? '5000' : '0' });

async function open(older) {
    installDom();
    signIn('/erp/adm/financas', ['finance.view']);
    const flow = { rows: [], filters: { from: '2026-11-22', until: '2027-03-22', grouping: 'day' } };
    const page = { flow, today: '2026-12-22', receivable: side(older), payable: side(0) };
    const { container } = await mount(React.createElement(Forecast, page));
    return container.textContent;
}

await test('overview: an empty period still says that older late titles stay out of the forecast', async () => {
    const note = 'Os vencidos há mais de 30 dias não entram na previsão.';
    assert.ok((await open(1)).includes(note));
    assert.equal((await open(0)).includes(note), false);
});
