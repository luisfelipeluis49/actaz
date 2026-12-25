// "Fechamento do mês" (#519, ADR 0100), and what a closed month changes in the entry form.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { installDom, mount } from './support/dom.mjs';
import { ALIAS, control, dialog, field, fill, isThere, press, signIn, submit, takeCalls } from './support/finance.mjs';

installDom();
const React = await import('react');
const load = async (page) =>
    (await bundle(`resources/js/pages/Erp/Finance/${page}.tsx`, `closing-${page}`, ALIAS)).default;
const MonthClosing = await load('MonthClosing');
const Ledger = await load('Index');

const PATH = '/erp/financeiro/fechamento';
const REVIEW = {
    month: '2027-06',
    closed: false,
    result: { recognition: 'competencia', income_cents: '1000000', expense_cents: '105000', result_cents: '895000' },
    payer_split: [],
    estimate: { net_due_cents: '163805', calculated: true },
    pending_lines: 0,
    drafts: 0,
    earlier_open: [],
    digest: 'seen',
};

async function open(review = {}, props = {}) {
    installDom();
    signIn(PATH, ['finance.view', 'finance.manage']);
    const page = {
        firm: { name: 'Souza Advogados' },
        months: [
            { month: '2027-06', closed: false },
            { month: '2027-05', closed: true },
        ],
        review: { ...REVIEW, ...review },
        history: [],
        can_view_taxes: true,
        can_close: true,
        can_reopen: true,
        ...props,
    };
    return (await mount(React.createElement(MonthClosing, page))).container.querySelector('main');
}
const said = (element) => element.textContent.replaceAll('\u00a0', ' ');

await test('closing: the page shows the figures, and closes the ones the person saw after a question', async () => {
    const main = await open();
    assert.match(said(main), /ReceitasR\$ 10\.000,00/);
    assert.match(said(main), /DespesasR\$ 1\.050,00/);
    assert.match(said(main), /R\$ 1\.638,05/);
    assert.match(said(main), /A estimativa não é uma declaração/);
    assert.match(said(main), /Nenhuma pendência encontrada/);
    assert.equal(control('maio de 2027', main) ?? null, null, 'the name comes with the state');
    await press('Fechar mês', main);
    assert.deepEqual(takeCalls(), [], 'nothing before the answer');
    assert.match(said(dialog()), /Fechar junho de 2027\?.*Só um administrador pode reabrir/);
    await press('Fechar mês', dialog());
    assert.deepEqual(takeCalls(), [['post', PATH, { month: '2027-06', digest: 'seen' }]]);
});

await test('closing: a self-employed lawyer sees who paid, because the closing keeps it', async () => {
    const row = (payer_type, total_cents, direction = 'entrada') => ({
        month: '2027-06',
        payer_type,
        direction,
        total_cents,
    });
    const payer_split = [
        row('PF', '90000'),
        row('PF', '-10000', 'saida'),
        row('PJ', '30000'),
        row('—', '5000', 'saida'),
    ];
    const main = said(await open({ payer_split, estimate: null }));
    assert.match(main, /Recebido de pessoas físicasR\$ 800,00Recebido de empresasR\$ 300,00Despesas/);
    assert.doesNotMatch(main, /Recebido de quem não tem/);
    assert.doesNotMatch(said(await open()), /Recebido de/, 'a firm has no such lines');
});

await test('closing: what is still open in the month is said first', async () => {
    const main = await open({ pending_lines: 1, drafts: 2, earlier_open: ['2027-05', '2027-02'] });
    assert.match(said(main), /1 linha do extrato ainda não foi conciliada\./);
    assert.match(said(main), /2 rascunhos de fatura deste mês ainda não foram emitidos/);
    assert.match(said(main), /2 meses anteriores com movimento continuam abertos \(o mais recente é maio de 2027\)/);
});

await test('closing: without the right there is no button, and the page says why', async () => {
    const main = await open({ estimate: null }, { can_close: false });
    assert.equal(isThere(control('Fechar mês', main)), false);
    assert.match(said(main), /Para fechar o mês, é preciso poder gerir o financeiro/);
    assert.doesNotMatch(said(main), /Estimativa de impostos/);
});

await test('closing: an administrator reopens with a reason; nobody else has the button', async () => {
    const reader = await open({ closed: true }, { can_reopen: false });
    assert.equal(isThere(control('Reabrir mês', reader)), false);
    assert.equal(isThere(control('Fechar mês', reader)), false);
    assert.match(said(reader), /Só um administrador do escritório pode reabrir/);

    const main = await open({ closed: true });
    await press('Reabrir mês', main);
    assert.equal(field('Motivo da reabertura', dialog()).required, true);
    await fill(field('Motivo da reabertura', dialog()), 'Nota com valor errado');
    await submit();
    assert.deepEqual(takeCalls(), [
        ['post', `${PATH}/reaberturas`, { month: '2027-06', reason: 'Nota com valor errado' }],
    ]);
});

await test('closing: the history says who, when and why', async () => {
    const history = [
        {
            month: '2027-06',
            closed_by: 'Ana Souza',
            closed_at: '05/07/2027 10:00',
            reopened_by: 'Usuário removido (3f2a)',
            reopened_at: '06/07/2027 09:00',
            reopen_reason: 'Nota com valor errado',
        },
    ];
    const main = await open({}, { history });
    assert.match(said(main), /Fechado por Ana Souza em 05\/07\/2027 10:00/);
    assert.match(said(main), /Reaberto por Usuário removido \(3f2a\) em 06\/07\/2027 09:00/);
    assert.match(said(main), /Motivo da reabertura: Nota com valor errado/);
});

async function openLedger(closed) {
    installDom();
    signIn('/erp/financeiro', ['finance.view', 'finance.manage']);
    const account = {
        id: 1,
        kind: 'banco',
        name: 'Conta corrente',
        active: true,
        balance_cents: '0',
        opened_on: '2027-01-01',
    };
    const rent = { id: 1, code: 'aluguel', name: 'Aluguel', nature: 'despesa', active: true };
    const entry = {
        id: 3,
        account_id: 1,
        account_name: 'Conta corrente',
        category_id: 1,
        category_name: 'Aluguel',
        nature: 'despesa',
        amount_cents: '1000',
        direction: 'saida',
        occurred_on: '2027-07-02',
        competence_month: '2027-07-01',
        description: 'Aluguel esquecido',
        corrects_month: '2027-06-01',
    };
    const page = {
        firm: { name: 'Souza Advogados' },
        accounts: [account],
        categories: [rent],
        entries: [entry],
        fiscal: { legal_form: 'sociedade', tax_regime: 'lucro_presumido', revenue_recognition: 'competencia' },
        personal_expense_warning: false,
        client_fund_overdue_count: 0,
        closed_months: closed,
    };
    return (await mount(React.createElement(Ledger, page))).container.querySelector('main');
}

await test('entry form: a correction names the closed month, and the list shows it', async () => {
    const main = await openLedger(['2027-06-01', '2027-05-01']);
    assert.match(said(main), /Corrige junho de 2027/);
    await press('Novo lançamento');
    const select = field('Corrige um mês fechado', dialog());
    assert.deepEqual(
        [...select.options].map((option) => option.value),
        ['', '2027-06-01', '2027-05-01'],
    );
    await fill(select, '2027-06-01');
    await fill(field('Categoria', dialog()), '1');
    await fill(field('Valor (R$)', dialog()), '10,00');
    await fill(field('Descrição', dialog()), 'Aluguel');
    await submit();
    assert.equal(takeCalls()[0][2].corrects_month, '2027-06-01');
});

await test('entry form: without a closed month it does not ask', async () => {
    await openLedger([]);
    await press('Novo lançamento');
    assert.equal(isThere(field('Corrige um mês fechado', dialog())), false);
});
