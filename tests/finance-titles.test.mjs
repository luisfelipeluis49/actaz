// Contas a pagar e a receber (#395): a new title and its instalments, a payment from the row, filters.
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { act, installDom, mount } from './support/dom.mjs';
import {
    ALIAS,
    control,
    dialog,
    dismissToasts,
    field,
    fill,
    isThere,
    press,
    signIn,
    submit,
    takeCalls,
} from './support/finance.mjs';

installDom();
const React = await import('react');
const { default: Titles } = await bundle('resources/js/pages/Erp/Finance/Titles.tsx', 'finance-titles', ALIAS);

const TITLE = {
    id: 3,
    kind: 'receber',
    category_id: 1,
    category_name: 'Honorários contratuais',
    default_account_id: 5,
    description: 'Honorários de dezembro',
    document_number: null,
    issued_on: '2026-12-01',
    due_on: '2026-12-15',
    competence_month: '2026-12-01',
    amount_cents: '120000',
    paid_cents: '0',
    outstanding_cents: '120000',
    status: 'aberto',
    overdue: true,
    installment_index: null,
    installment_total: null,
    contact_name: 'Mário Prado',
    contact_email_available: true,
    contact_phone_available: false,
    case_reference: '0004520-42.2024.8.26.9999',
};
const PAID = { id: 8, title_id: 3, entry_id: 4, principal_cents: '120000', acrescimo_cents: '0', desconto_cents: '0' };
const NO_FILTERS = {
    status: null,
    overdue: null,
    due_from: null,
    due_until: null,
    category_id: null,
    contact_id: null,
    legal_case_id: null,
    forecast: null,
};

async function open(props = {}, permissions = ['finance.view', 'finance.manage'], isAdministrator = false) {
    installDom();
    signIn('/erp/financeiro/titulos', permissions, { isAdministrator });
    globalThis.fetch = async () => ({ ok: false, status: 404, headers: new Map() });
    const page = {
        firm: { name: 'Souza Advogados' },
        kind: 'receber',
        filters: NO_FILTERS,
        accounts: [{ id: 5, name: 'Conta corrente', active: true }],
        categories: [
            { id: 1, name: 'Honorários contratuais', nature: 'receita', active: true },
            { id: 2, name: 'Aluguel', nature: 'despesa', active: true },
        ],
        titles: [TITLE],
        settlements: [],
        own_titles: { title_ids: [], alone_ids: [] },
        linked_titles: [],
        charge_settings: [],
        reminders: [],
        charge_previews: [],
        preview_date: '2026-12-21',
        collection_note: 'Aviso de cobrança.',
        totals: { open_cents: '120000', overdue_cents: '120000', paid_period_cents: '0' },
        ...props,
    };
    const { container } = await mount(React.createElement(Titles, page));
    return container;
}

await test('titles: the header sums up, and an overdue title says for how long', async () => {
    const container = await open();
    assert.match(container.querySelector('main').textContent, /R\$\s1\.200,00 em aberto, R\$\s1\.200,00 vencidos/);
    assert.match(container.querySelector('tbody').textContent, /Vencido há 6 dias/);
    const late = container.querySelector('a[href="/erp/financeiro/titulos?kind=receber&overdue=true"]');
    assert.match(late.textContent, /Vencidos/, 'the tile filters');
    const good = await open({ totals: { open_cents: '120000', overdue_cents: '0', paid_period_cents: '0' } });
    assert.match(good.textContent, /nada vencido/);
});

await test('titles: a new title says which instalments it will create, and posts what the server expects', async () => {
    await open();
    await press('Nova conta a receber');
    const form = dialog();
    const options = [...field('Categoria', form).options].map((option) => option.textContent);
    assert.equal(options.includes('Aluguel'), false, 'only categories of this kind');
    await fill(field('Descrição', form), 'Consultoria');
    await fill(field('Categoria', form), '1');
    await fill(field('Valor total (R$)', form), '100,00');
    await fill(field('Vencimento', form), '2027-01-31');
    assert.equal(form.textContent.includes('parcelas'), false, 'one instalment needs no explanation');
    await fill(field('Parcelas', form), '3');
    const plan = '3 parcelas, a primeira de R$ 33,34 e as outras de R$ 33,33, de 31/01 a 01/04/2027';
    assert.equal(form.textContent.replaceAll('\u00a0', ' ').includes(plan), true, 'no 31st: the first day after it');
    await submit();
    const [method, url, data] = takeCalls().find(([name]) => name === 'post');
    assert.deepEqual([method, url], ['post', '/erp/financeiro/titulos']);
    const { issued_on: issued, competence_month: month, ...rest } = data;
    assert.match(`${issued} ${month}`, /^\d{4}-\d\d-\d\d \d{4}-\d\d-01$/);
    assert.deepEqual(rest, {
        kind: 'receber',
        category_id: 1,
        default_account_id: null,
        contact_id: null,
        legal_case_id: null,
        description: 'Consultoria',
        document_number: null,
        due_on: '2027-01-31',
        amount_brl: '100,00',
        installments: 3,
    });
    assert.equal(isThere(dialog()), false, 'saved: the dialog is gone');
    assert.match(document.body.textContent, /3 parcelas criadas/);
    await dismissToasts();
});

await test('titles: a refused field behind "Mais opções" is shown, with the focus on it', async () => {
    await open();
    await press('Nova conta a receber');
    assert.equal(isThere(field('Número do documento', dialog())), false);
    globalThis.__INERTIA_ERRORS__ = { document_number: 'Número repetido.' };
    await submit();
    const refused = field('Número do documento', dialog());
    assert.equal(refused.getAttribute('aria-invalid'), 'true');
    assert.equal(document.activeElement === refused, true);
    assert.match(dialog().textContent, /Número repetido\./);
});

await test('titles: a payment starts in the row, and a refusal of the server stays in sight', async () => {
    const container = await open({ kind: 'pagar', titles: [{ ...TITLE, kind: 'pagar' }] });
    await press('Pagar Honorários de dezembro', container);
    assert.equal(field('Principal (R$)', dialog()).value, '1200,00');
    globalThis.__INERTIA_ERRORS__ = { sod: 'Quem cadastrou o título não pode efetuar a baixa.' };
    await submit();
    assert.equal(
        dialog().querySelector('[role="alert"]').textContent,
        'Quem cadastrou o título não pode efetuar a baixa.',
    );
    globalThis.__INERTIA_ERRORS__ = undefined;
    takeCalls();
    await submit();
    const [post, reload] = takeCalls();
    assert.equal(post[1], '/erp/financeiro/titulos/3/baixas');
    assert.deepEqual(post[2], {
        account_id: '5',
        principal_brl: '1200,00',
        acrescimo_brl: '0,00',
        desconto_brl: '0,00',
        paid_on: '2026-12-21',
    });
    assert.deepEqual(reload, ['reload'], 'the list on screen is read again, with its filters');
    assert.equal(isThere(dialog()), false);
});

await test('titles: a paid title has its history in place, and undoing a payment asks first', async () => {
    const settled = { ...TITLE, status: 'quitado', overdue: false, outstanding_cents: '0' };
    const container = await open({
        titles: [settled],
        settlements: [{ ...PAID, paid_on: '2026-12-18', reversed: false }],
    });
    assert.equal(isThere(control('Receber', container.querySelector('tbody'))), false, 'nothing left to receive');
    await press('Ações de Honorários de dezembro', container);
    await press('Histórico de baixas');
    assert.match(container.querySelector('tbody').textContent, /18\/12\/2026.*sem acréscimo nem desconto/);
    await press('Estornar', container.querySelector('tbody'));
    assert.deepEqual(takeCalls(), [], 'nothing happens before the answer');
    await press('Estornar baixa', dialog());
    assert.deepEqual(takeCalls()[0].slice(0, 2), ['post', '/erp/financeiro/baixas/8/estornos']);
});

await test('titles: a payment of a closed month says both days, and a refused undo is read', async () => {
    const settled = { ...TITLE, status: 'quitado', overdue: false, outstanding_cents: '0' };
    const paid = { ...PAID, paid_on: '2026-12-10', provider_paid_on: '2026-11-28', reversed: false };
    const container = await open({ titles: [settled], settlements: [paid] });
    await press('Ações de Honorários de dezembro', container);
    await press('Histórico de baixas');
    assert.match(container.querySelector('tbody').textContent, /Pago em 28\/11\/2026, registrado em 10\/12/);
    globalThis.__INERTIA_ERRORS__ = { settlement_id: 'Desfaça a conciliação bancária antes.' };
    await press('Estornar', container.querySelector('tbody'));
    await press('Estornar baixa', dialog());
    takeCalls();
    assert.match(document.body.textContent, /A baixa não foi estornadaDesfaça a conciliação bancária antes\./);
    await dismissToasts();
});

await test('titles: filters that hide everything can be cleared, and keep the kind of list', async () => {
    const container = await open({ titles: [], filters: { ...NO_FILTERS, status: 'quitado', contact_id: 7 } });
    assert.match(container.textContent, /Nenhum título com estes filtros/);
    await act(() => [...container.querySelectorAll('button')].find((b) => b.textContent === 'Limpar filtros').click());
    assert.deepEqual(takeCalls(), [['get', '/erp/financeiro/titulos', { kind: 'receber' }]]);
});

await test('titles: who may only look has no way to create, receive or cancel', async () => {
    const container = await open({}, ['finance.view']);
    assert.equal(isThere(control('Nova conta a receber', container)), false);
    assert.equal(isThere(control('Receber', container.querySelector('tbody'))), false);
    assert.match(container.querySelector('tbody').textContent, /Honorários de dezembro/);
});

await test('titles: a case filter shows as chosen and says what it leaves out, whatever it lists', async () => {
    const sentence = 'Faturas e reembolsos que também incluem um processo restrito não aparecem nesta lista.';
    const plain = await open();
    assert.equal(plain.textContent.includes(sentence), false);
    const container = await open({
        titles: [],
        filters: { ...NO_FILTERS, legal_case_id: 4, forecast: true },
        case_label: null,
    });
    assert.ok(container.textContent.includes(sentence), 'said also when the case cannot be named');
    for (const name of ['Processo selecionado', 'Só o que entra na previsão']) {
        assert.equal(control(name, container)?.getAttribute('aria-pressed'), 'true', name);
    }
    await press('Só o que entra na previsão', container);
    assert.deepEqual(takeCalls(), [['get', '/erp/financeiro/titulos', { kind: 'receber', legal_case_id: '4' }]]);
});

await test('titles: who created a title reads why they cannot receive it, in the place of the form', async () => {
    const own = { own_titles: { title_ids: [TITLE.id], alone_ids: [TITLE.id] } };
    const manager = ['finance.view', 'finance.manage'];
    const container = await open(own, manager, true);
    await press('Receber Honorários de dezembro', container);
    assert.equal(isThere(dialog().querySelector('form')), false, 'nothing to fill in for nothing');
    assert.match(dialog().textContent, /Outra pessoa precisa registrar esta baixa/);
    assert.match(dialog().textContent, /ninguém mais no escritório pode fazer isso/);
    assert.equal(control('Abrir Usuários & Perfis', dialog()).getAttribute('href'), '/adm/users');
    await press('Entendi', dialog());
    assert.equal(isThere(dialog()), false);
    assert.deepEqual(takeCalls(), []);

    const other = await open({ own_titles: { title_ids: [TITLE.id], alone_ids: [] } }, manager);
    await press('Receber Honorários de dezembro', other);
    assert.match(dialog().textContent, /Fale com um administrador/);
    assert.equal(dialog().textContent.includes('ninguém mais'), false);
    assert.equal(isThere(control('Abrir Usuários & Perfis', dialog())), false, 'the page is for administrators');
});

await test('titles: a title of an invoice or of a fee event is cancelled there, whoever asks', async () => {
    const manager = ['finance.view', 'finance.manage'];
    const openCancel = async (origin) => {
        const props = {
            own_titles: { title_ids: [TITLE.id], alone_ids: [TITLE.id] },
            linked_titles: [{ title_id: TITLE.id, ...origin }],
        };
        const container = await open(props, manager, true);
        await press('Ações de Honorários de dezembro', container);
        await press('Cancelar título');
        assert.equal(isThere(dialog().querySelector('form')), false);
        assert.equal(dialog().textContent.includes('segregação'), false, 'relaxing the rule would not help');
        return container;
    };
    const invoice = '/erp/financeiro/faturamento?q=12';
    const container = await openCancel({ source: 'fatura', href: invoice });
    assert.match(dialog().textContent, /Cancele pela fatura/);
    assert.equal(control('Abrir a fatura', dialog()).getAttribute('href'), invoice);
    await press('Entendi', dialog());
    await press('Receber Honorários de dezembro', container);
    assert.match(dialog().textContent, /quem cadastra não dá baixa/, 'receiving it still needs another person');
    assert.equal(dialog().textContent.includes('cancela'), false);

    await openCancel({ source: 'honorario', href: null });
    assert.match(dialog().textContent, /Cancele pelo evento de honorários/);
    assert.match(dialog().textContent, /Quem tem acesso ao processo/);
    assert.equal(isThere(control('Abrir honorários do processo', dialog())), false);
});
