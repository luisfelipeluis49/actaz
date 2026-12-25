// Agreed fees on invoices, how a case bills them, and what the client reads (#519).
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { act, installDom, mount } from './support/dom.mjs';
import { ALIAS, control, dialog, field, fill, isThere, press, signIn, submit, takeCalls } from './support/finance.mjs';
import { EMITTED_INVOICE, invoicingProps, PARTIES, PAYMENT } from './support/invoicing-props.mjs';

installDom();
const React = await import('react');
const load = async (path) =>
    (await bundle(`resources/js/pages/Erp/${path}.tsx`, `fees-${path.replaceAll('/', '-')}`, ALIAS)).default;
const Invoicing = await load('Finance/Invoicing');
const InvoiceClient = await load('Finance/InvoiceClient');
const Ledger = await load('Finance/Index');
const Fees = await load('Law/Cases/Fees');

const URL = '/erp/financeiro/faturamento';
const plain = (element) => element.textContent.replaceAll('\u00a0', ' ');

async function open(Page, props, more = {}) {
    installDom();
    signIn(URL, ['finance.view', 'finance.manage'], more);
    const { container } = await mount(React.createElement(Page, { firm: { name: 'Souza Advogados' }, ...props }));
    return container;
}

const FEE = {
    fee: 'mensal:4:2027-03',
    client_id: 7,
    client_name: 'Cliente Modelo',
    case_label: 'Consultoria',
    description: 'Honorários mensais — 03/2027',
    due_on: null,
    amount_cents: '150000',
};
const HOURS = {
    time_entry_id: 1,
    client_id: 7,
    client_name: 'Cliente Modelo',
    case_label: 'Consultoria',
    minutes: 60,
    band_code: 'pleno',
    amount_cents: '35000',
};

await test('a due fee is ticked, and hours that it may already pay for are not', async () => {
    const other = { ...HOURS, time_entry_id: 2, case_label: 'Ação avulsa', covered_by_fee: false };
    const container = await open(Invoicing, {
        ...invoicingProps({ fee_queue: [FEE], queue: [{ ...HOURS, covered_by_fee: true }, other] }),
    });
    const queue = container.querySelector('[aria-labelledby="queue-title"]');
    assert.match(plain(queue), /Honorários mensais — 03\/2027/);
    assert.match(plain(queue), /pode já pagar estas horas/);
    assert.match(plain(queue), /R\$ 1\.850,00/, 'the fee and the hours of the other case');
    await press('Criar rascunho com atividades selecionadas', queue);
    const [method, address, data] = takeCalls()[0];
    assert.deepEqual([method, address], ['post', URL]);
    assert.deepEqual([data.fees, data.time_entry_ids, data.client_id], [['mensal:4:2027-03'], [2], 7]);
});

await test('a fee that nobody planned says where it is solved', async () => {
    const waiting = {
        kind: 'honorario',
        id: 4,
        legal_case_id: 4,
        case_label: 'Consultoria',
        client_id: 7,
        client_name: 'Cliente Modelo',
        missing: 'sem_cobranca',
        done_on: '2027-03-10',
        minutes: null,
        amount_cents: '150000',
    };
    const container = await open(Invoicing, invoicingProps({ blocked: [waiting] }));
    const card = container.querySelector('[aria-labelledby="blocked-title"]');
    assert.match(plain(card), /1 honorário combinado · R\$ 1\.500,00/);
    const link = control('Abrir honorários do processo', card);
    assert.equal(link.getAttribute('href'), '/erp/juridico/cases/4/honorarios');
});

const PLAN = {
    revision: 0,
    kind: 'contratual_fixo',
    amount_cents: '1000000',
    agreed_month: '2027-01',
    first_month: null,
    last_month: null,
    pauses: [],
    billed_months: [],
    instalments: [],
    charged_before_cents: '0',
    event_cents: '0',
    left_cents: '1000000',
    missing: 'sem_cobranca',
};
const casePage = (plan) => ({
    legal_case: { id: 4, title: 'Consultoria', case_number: null, is_sealed: false, status: 'active', contact_id: 7 },
    agreements: [],
    events: [],
    reciprocal: [],
    destaque_requests: [],
    members: [],
    accounts: [],
    can_manage: true,
    can_cancel: false,
    billing_plan: { ...PLAN, ...plan },
});
const send = (container) =>
    act(() =>
        container
            .querySelector('#case-fee-plan')
            .closest('section')
            .querySelector('form')
            .dispatchEvent(new window.Event('submit', { bubbles: true, cancelable: true })),
    );

await test('a fixed fee is divided into instalments that add up to what is left of it', async () => {
    const container = await open(Fees, casePage({}));
    assert.match(plain(container), /nada deste honorário entra na fila/);
    await press('Definir cobrança', container);
    await fill(field('Já cobrado fora daqui', container), '1.000,00');
    await fill(field('Número de parcelas', container), '4');
    await fill(field('Primeiro vencimento', container), '2027-01-31');
    await press('Dividir', container);
    assert.match(plain(container), /Falta cobrar: R\$ 9\.000,00 · Soma das parcelas: R\$ 9\.000,00/);
    await send(container);
    const [method, address, data] = takeCalls().at(-1);
    assert.deepEqual([method, address], ['put', '/erp/juridico/cases/4/honorarios/cobranca']);
    assert.deepEqual(data.instalments[1], { due_on: '2027-03-01', amount_brl: '2250,00' });
    assert.equal(data.instalments.length, 4);
    assert.equal(data.revision, 0);
});

await test('a retainer has a start, an end and pauses, and what was billed stays', async () => {
    const container = await open(
        Fees,
        casePage({
            kind: 'contratual_mensal',
            revision: 3,
            first_month: '2027-01',
            pauses: [{ from_month: '2027-02', to_month: '2027-02' }],
            billed_months: ['2027-01'],
            missing: null,
            left_cents: null,
        }),
    );
    assert.match(plain(container), /Desde 01\/2027, sem fim/);
    assert.match(plain(container), /De 02\/2027 a 02\/2027/);
    await press('Alterar cobrança', container);
    assert.equal(isThere(field('Número de parcelas', container)), false, 'a retainer has no instalments');
    await fill(field('Último mês (opcional)', container), '2027-12');
    await press('Remover pausa 1', container);
    await send(container);
    const data = takeCalls().at(-1)[2];
    assert.deepEqual([data.revision, data.first_month, data.last_month], [3, '2027-01', '2027-12']);
    assert.deepEqual(data.pauses, []);
});

const DOCUMENT = {
    ...EMITTED_INVOICE,
    number: '2027/000001',
    description: 'Honorários advocatícios — Fatura nº 2027/000001 — Ref. 03/2027',
    autonomous: false,
    total_minutes: 0,
};
const MONTH = {
    kind: 'honorario',
    description: 'Honorários mensais — 03/2027',
    minutes: null,
    worked_on: null,
    amount_cents: '100000',
    case_label: 'CN-1',
    masked: false,
    band: null,
    rate_cents: null,
};

await test('the client reads who bills, who pays, for what and where to pay', async () => {
    const page = { invoice: DOCUMENT, items: [MONTH], parties: PARTIES, payment: PAYMENT };
    const container = await open(InvoiceClient, page);
    const text = plain(container);
    for (const shown of [
        'Souza Advogados',
        'CNPJ 11.222.333/0001-81',
        'Cliente: Cliente Modelo',
        'CPF 529.982.247-25',
        'Honorários mensais — 03/2027',
        'PIX (e-mail): financeiro@exemplo.adv.br',
        'Banco 001, agência 1234-5, conta 998877',
    ])
        assert.ok(text.includes(shown), `${shown} is missing`);
    assert.doesNotMatch(text, /Integrante|Total de horas|Faixa/, 'no member, and no empty columns');
});

await test('no reminder of the firm is on the page of the client', async () => {
    for (const invoice of [
        DOCUMENT,
        { ...DOCUMENT, autonomous: true },
        { ...DOCUMENT, csll_cents: null },
        { ...DOCUMENT, csll_cents: null, typed_withheld_cents: '46500', typed_withheld_kind: 'recibo' },
    ]) {
        const container = await open(InvoiceClient, { invoice, items: [MONTH], parties: PARTIES, payment: null });
        assert.doesNotMatch(
            plain(container),
            /Conferir|Emitir|Anexar|registrar a NFS-e|pelo sistema|digitad|Como pagar/,
        );
    }
});

const DRAFT = { ...EMITTED_INVOICE, status: 'rascunho', invoice_number: null, issued_on: null, due_on: null };
const ACTIVITY = {
    id: 9,
    invoice_id: 42,
    kind: 'tempo',
    description: 'Serviços advocatícios',
    quantity_minutes: 60,
    amount_cents: '35000',
    worked_on: '2027-03-10',
    work_note: 'Rever tese com o sócio',
    has_own_text: false,
};

await test('a person writes what the client reads, and the note of the team is only offered', async () => {
    const container = await open(Invoicing, invoicingProps({ invoices: [DRAFT], drafts: { 42: [ACTIVITY] } }));
    assert.doesNotMatch(plain(container), /Rever tese/);
    await press('Alterar o texto para o cliente da atividade de 10/03/2027', container);
    assert.match(plain(container), /Anotação da equipe \(o cliente não vê\)Rever tese com o sócio/);
    const text = field('O que o cliente lê nesta linha', container);
    assert.equal(text.value, '', 'nothing is copied by itself');
    await fill(text, 'Reunião sobre a contestação');
    await act(() => text.form.dispatchEvent(new window.Event('submit', { bubbles: true, cancelable: true })));
    const [method, address, data] = takeCalls().at(-1);
    assert.deepEqual([method, address], ['patch', `${URL}/42/itens/9/texto`]);
    assert.deepEqual(data, { text: 'Reunião sobre a contestação' });
});

await test('before the first invoice, the page says that it would not tell where to pay', async () => {
    const without = { has_receiving_account: false };
    const administrator = await open(Invoicing, invoicingProps(without));
    assert.equal(control('Abrir Financeiro', administrator).getAttribute('href'), '/erp/financeiro');
    const other = await open(Invoicing, invoicingProps({ ...without, is_admin: false }));
    assert.match(plain(other), /Peça a um administrador para escolher a conta/);
    assert.doesNotMatch(plain(await open(Invoicing, invoicingProps())), /onde pagar/);
});

await test('only an administrator chooses the account of the invoices, and the number stays hidden', async () => {
    const account = {
        id: 1,
        kind: 'banco',
        name: 'Conta corrente',
        bank_code: '001',
        branch: '1234-5',
        account_number_last4: '8877',
        account_number_present: true,
        active: true,
        shown_on_invoices: false,
        opening_balance_cents: '0',
        opened_on: '2027-01-02',
        balance_cents: '0',
    };
    const page = {
        accounts: [account],
        pix_keys: { 1: 'financeiro@exemplo.adv.br' },
        categories: [],
        entries: [],
        fiscal: { legal_form: 'sociedade', tax_regime: 'simples_nacional', revenue_recognition: 'caixa' },
        personal_expense_warning: false,
        client_fund_overdue_count: 0,
    };
    const manager = await open(Ledger, page);
    await press('Contas', manager);
    await press('Ações de Conta corrente', manager);
    assert.equal(isThere(control('Dados para receber')), false);

    const container = await open(Ledger, page, { isAdministrator: true });
    await press('Contas', container);
    await press('Ações de Conta corrente', container);
    await press('Dados para receber');
    assert.match(plain(dialog()), /Deixe em branco para manter o número atual \(final 8877\)/);
    assert.equal(field('Chave PIX', dialog()).value, 'financeiro@exemplo.adv.br');
    await act(() => dialog().querySelector('input[type="checkbox"]').click());
    await submit();
    const [method, address, data] = takeCalls().at(-1);
    assert.deepEqual([method, address], ['put', '/erp/financeiro/contas/1/recebimento']);
    assert.deepEqual([data.account_number, data.shown_on_invoices], ['', true]);
});
