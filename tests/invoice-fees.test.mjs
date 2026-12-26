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
    notes: [],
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
    await press('Criar rascunho com os itens selecionados', queue);
    const [method, address, data] = takeCalls()[0];
    assert.deepEqual([method, address], ['post', URL]);
    assert.deepEqual([data.fees, data.time_entry_ids, data.client_id], [['mensal:4:2027-03'], [2], 7]);
});

await test('a fee that an event may already charge waits for a person, with the reason', async () => {
    const note = 'O evento de honorários de 05/02/2027, de R$ 1.500,00, não diz a que mês ou parcela se refere.';
    const january = { ...FEE, fee: 'mensal:4:2027-01', description: 'Honorários mensais — 01/2027', notes: [note] };
    const container = await open(Invoicing, invoicingProps({ fee_queue: [january, FEE] }));
    assert.ok(plain(container).includes(note));
    await press('Criar rascunho com os itens selecionados', container);
    assert.deepEqual(takeCalls()[0][2].fees, ['mensal:4:2027-03']);
});

await test('hours are ticked by the fee of the day they were worked', async () => {
    const before = { ...HOURS, time_entry_id: 1, covered_by_fee: false };
    const later = { ...HOURS, time_entry_id: 2, covered_by_fee: true };
    const container = await open(Invoicing, invoicingProps({ queue: [before, later] }));
    assert.match(plain(container), /pode já pagar estas horas/, 'also when only a later row is covered');
    await press('Criar rascunho com os itens selecionados', container);
    assert.deepEqual(takeCalls()[0][2].time_entry_ids, [1]);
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
    bills_months: false,
    bills_instalments: true,
    monthly_cents: null,
    fixed_cents: '1000000',
    agreed_month: '2027-01',
    first_month: null,
    last_month: null,
    closed_in: null,
    pauses: [],
    billed_months: [],
    instalments: [],
    charged_before_cents: '0',
    billed_cents: '0',
    left_cents: '1000000',
    given_up_cents: '0',
    kept_cents: '0',
    fixed_client: null,
    unplanned: [],
    above_price: [],
    missing: ['sem_cobranca'],
    unanswered_version: null,
    earlier_fees: [],
    open_sources: [],
};
const casePage = (plan) => ({
    legal_case: { id: 4, title: 'Consultoria', case_number: null, is_sealed: false, status: 'active', contact_id: 7 },
    agreements: [],
    standing_fees: [],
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
            bills_months: true,
            bills_instalments: false,
            monthly_cents: '150000',
            fixed_cents: null,
            revision: 3,
            first_month: '2027-01',
            pauses: [{ from_month: '2027-02', to_month: '2027-02' }],
            billed_months: ['2027-01'],
            missing: [],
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

await test('the form names the open instalments that it takes over, and keeps the billed ones', async () => {
    const part = {
        number: 1,
        total: 2,
        due_on: '2027-02-10',
        amount_cents: '600000',
        rest_cents: '0',
        hold: 'cobrada',
    };
    const instalments = [
        { ...part, id: 7 },
        {
            ...part,
            id: 8,
            number: 2,
            due_on: '2027-04-10',
            amount_cents: '400000',
            rest_cents: '400000',
            hold: 'aberta',
        },
    ];
    const plan = { revision: 2, instalments, billed_cents: '600000', left_cents: '400000', missing: [] };
    const container = await open(Fees, casePage(plan));
    assert.match(plain(container), /1 de 2.*Já cobrada.*2 de 2.*A faturar/);
    await press('Alterar cobrança', container);
    assert.match(plain(container), /Falta cobrar: R\$ 4\.000,00 · Soma das parcelas: R\$ 4\.000,00/);
    await send(container);
    const data = takeCalls().at(-1)[2];
    assert.deepEqual(data.open_instalments, [8]);
    assert.deepEqual(data.instalments, [{ due_on: '2027-04-10', amount_brl: '4000,00' }]);
});

await test('the form keeps what an earlier fee left owed apart, and a person can give it up', async () => {
    const part = { number: 4, total: 6, due_on: '2027-04-10', amount_cents: '100000', rest_cents: '100000' };
    const instalments = [
        { ...part, id: 4, client: 'Clara Sato', hold: 'anterior' },
        { ...part, id: 3, number: 3, hold: 'desistida' },
        { ...part, id: 5, number: 5, due_on: '2027-05-10', rest_cents: '50000', hold: 'cobrada' },
    ];
    const plan = { revision: 1, instalments, fixed_cents: '600000', left_cents: '600000', missing: [] };
    const container = await open(Fees, casePage(plan));
    assert.match(plain(container), /A faturar, de outro honorário/);
    assert.match(plain(container), /4 de 6, de Clara Sato/);
    assert.match(plain(container), /3 de 6.*Não será cobrada/);
    assert.match(plain(container), /Falta faturar R\$ 500,00/);
    await press('Alterar cobrança', container);
    assert.match(plain(container), /Falta cobrar: R\$ 6\.000,00 · Soma das parcelas: R\$ 6\.000,00/);
    const included = [...container.querySelectorAll('button[aria-label]')].map((e) => e.getAttribute('aria-label'));
    const notices = included.filter((label) => /CBS|valor combinado|tribut/i.test(label));
    assert.ok(notices.length >= 2, `the notice is beside both amounts: ${included.join()}`);
    const giveUp = [...container.querySelectorAll('input[type=checkbox]')];
    assert.equal(giveUp.length, 1, 'only what is of the earlier fee and not charged');
    await act(() => giveUp[0].click());
    await send(container);
    const data = takeCalls().at(-1)[2];
    assert.deepEqual([data.given_up, data.open_instalments], [[4], []]);
    assert.equal(data.instalments.length, 1);
});

await test('what is given up is not planned again, and the rest of a replaced fee can be given up', async () => {
    const plan = {
        revision: 1,
        fixed_cents: '1000000',
        fixed_client: 'Clara Sato',
        billed_cents: '300000',
        given_up_cents: '200000',
        unplanned: [{ version: 2, amount_cents: '90000', client: null }],
        missing: ['fixo_sem_cobranca'],
    };
    const container = await open(Fees, casePage(plan));
    assert.match(plain(container), /parte dele nunca entrou em uma cobrança/);
    assert.match(plain(container), /Não será mais cobrado: R\$ 2\.000,00/);
    assert.match(plain(container), /Valor combinado com Clara Sato: R\$ 10\.000,00/);
    await press('Alterar cobrança', container);
    assert.match(plain(container), /Falta cobrar: R\$ 5\.000,00/);
    assert.match(plain(container), /Não cobrar mais R\$ 900,00 de um valor fixo anterior, que ficaram sem parcela/);
    await act(() => container.querySelector('input[type=checkbox]').click());
    await send(container);
    assert.deepEqual(takeCalls().at(-1)[2].given_up_rests, [2]);
});

await test('a new price that is used up says what to do, also after the plan was saved', async () => {
    const said = async (cents, client, missing) => {
        const above = [{ version: 1, amount_cents: cents, client }];
        return plain(await open(Fees, casePage({ above_price: above, missing })));
    };
    const listed = await said('500000', null, ['fixo_ja_cobrado']);
    assert.match(listed, /O que já foi cobrado passa em R\$ 5\.000,00 do valor fixo combinado\. /);
    assert.match(listed, /registre outra versão do acordo com o total dos dois valores/);
    assert.match(listed, /salve como está/);
    assert.doesNotMatch(listed, /item manual/);
    const known = await said('500000', 'Clara Sato', []);
    assert.match(known, /passa em R\$ 5\.000,00 do valor fixo combinado com Clara Sato/);
    assert.doesNotMatch(known, /salve como está/);
    // Another version would be a fee of the client of the case now.
    assert.doesNotMatch(known, /total dos dois valores/);
    assert.match(known, /acrescente um item manual a uma fatura desse cliente/);
    assert.match(await said('0', null, ['fixo_ja_cobrado']), /Não falta cobrar nada do novo valor fixo/);
});

await test('the choice between a new price and a further fee says what was charged', async () => {
    const before = [
        { id: 1, version: 1, fee_kind: 'contratual_fixo', amount_cents: '1000000', effective_on: '2027-01-01' },
    ];
    const hint = async (plan, agreements = before) => {
        const container = await open(Fees, { ...casePage(plan), agreements });
        await press('Nova versão do acordo', container);
        return plain(container);
    };
    const charged = await hint({ billed_cents: '900000', charged_before_cents: '100000', missing: [] });
    assert.match(charged, /conta como parte do novo \(já cobrado: R\$ 10\.000,00\)/);
    assert.match(charged, /Para um honorário a mais, como o de um recurso, escolha “Soma ao anterior”/);
    assert.doesNotMatch(await hint({ missing: [] }), /já cobrado:/);
    // What another client was charged does not count for this one.
    assert.doesNotMatch(await hint({ billed_cents: '900000', fixed_client: 'Clara Sato' }), /já cobrado:/);
    const monthly = await hint({ billed_cents: '900000' }, [{ ...before[0], fee_kind: 'contratual_mensal' }]);
    assert.match(monthly, /“Substitui” encerra o anterior/);
});

await test('the text for a fee after the last month leads to the pause', async () => {
    const container = await open(Fees, casePage({ bills_months: true, missing: ['fora_do_periodo'] }));
    assert.match(plain(container), /mude o primeiro ou o último mês e registre uma pausa/);
});

const JANUARY = {
    target: 'mes:2027-01',
    description: 'Honorários mensais — 01/2027',
    due_on: null,
    amount_cents: '150000',
};
const EVENT = {
    id: 3,
    event_kind: 'contratual',
    amount_cents: '150000',
    stage: 'a_receber',
    recognition_on: '2027-02-05',
    case_reference: 'CN-1',
    receivable_title_id: 11,
    settlement_id: null,
    fee_target: null,
    titles: [],
};
const options = (select) => [...select.options].map((option) => option.textContent.replaceAll('\u00a0', ' '));

await test('a contractual event asks which month or instalment it stands for', async () => {
    const page = { ...casePage({ open_sources: [JANUARY] }), events: [{ event: EVENT, history: [] }] };
    const container = await open(Fees, page);
    assert.match(plain(container), /não diz a que mês ou parcela se refere/);
    await press('Informar mês ou parcela', container);
    const question = field('A que mês ou parcela este valor se refere?', container);
    assert.equal(question.required, true);
    assert.deepEqual(options(question), [
        'Escolha o mês ou a parcela',
        'Honorários mensais — 01/2027 (R$ 1.500,00)',
        'Nenhum: é um valor à parte',
    ]);

    const answered = { ...EVENT, fee_target: 'Mês 01/2027' };
    const said = await open(Fees, { ...page, events: [{ event: answered, history: [] }] });
    assert.match(plain(said), /Referente a: Mês 01\/2027/);
    await press('Registrar previsão condicional', said);
    assert.equal(isThere(field('A que mês ou parcela este valor se refere?', said)), true);
    await fill(said.querySelector('[name="kind"]'), 'exito');
    assert.equal(isThere(field('A que mês ou parcela este valor se refere?', said)), false, 'a success fee is apart');

    const hourly = await open(Fees, { ...page, billing_plan: null });
    assert.doesNotMatch(plain(hourly), /a que mês ou parcela se refere/, 'no fee to stand for');
});

const AGREEMENT = {
    id: 21,
    version: 1,
    fee_kind: 'contratual_fixo',
    amount_cents: '600000',
    success_bps: null,
    minimum_cents: null,
    contract_reference: null,
    contract_reference_date: null,
    contract_filed_on: null,
    has_retention_clause: false,
    effective_on: '2027-01-01',
    adds_to_previous: null,
    replaced_versions: null,
    supersedes_id: null,
};

await test('a new fee says whether it replaces the one before it', async () => {
    const first = await open(Fees, { ...casePage({}), billing_plan: null });
    await press('Nova versão do acordo', first);
    assert.equal(isThere(field('E o valor combinado antes?', first)), false, 'there is nothing before it');

    const second = { ...AGREEMENT, id: 22, version: 2, amount_cents: '400000' };
    const plan = { missing: ['sem_resposta'], unanswered_version: 2 };
    const container = await open(Fees, { ...casePage(plan), agreements: [second, AGREEMENT] });
    assert.match(plain(container), /A versão 2 do acordo \(R\$ 4\.000,00\) não diz se substitui/);
    const old = field('E o valor combinado antes?', container);
    assert.deepEqual(options(old), ['Escolha uma opção', 'Substitui o valor anterior', 'Soma ao anterior']);

    const answered = { ...second, adds_to_previous: true };
    const done = await open(Fees, { ...casePage({}), agreements: [answered, AGREEMENT] });
    assert.match(plain(done), /Soma ao anterior/);
    await press('Nova versão do acordo', done);
    assert.equal(isThere(field('E o valor combinado antes?', done)), true);
    await fill(done.querySelector('[name="fee_kind"]'), 'exito');
    assert.equal(isThere(field('E o valor combinado antes?', done)), false, 'a success fee comes on top');

    const hours = { ...AGREEMENT, fee_kind: 'hora', amount_cents: null };
    const later = await open(Fees, { ...casePage({}), billing_plan: null, agreements: [hours] });
    await press('Nova versão do acordo', later);
    await fill(later.querySelector('[name="fee_kind"]'), 'contratual_mensal');
    assert.equal(isThere(field('E o valor combinado antes?', later)), true, 'hours may go on beside a monthly fee');
    await fill(later.querySelector('[name="fee_kind"]'), 'hora');
    assert.equal(isThere(field('E o valor combinado antes?', later)), false, 'a new price for hours');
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
    await press('Alterar texto para o cliente da atividade de 10/03/2027', container);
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
    const without = { receiving: 'not_chosen' };
    const administrator = await open(Invoicing, invoicingProps(without));
    assert.equal(control('Abrir Financeiro', administrator).getAttribute('href'), '/erp/financeiro');
    const other = await open(Invoicing, invoicingProps({ ...without, is_admin: false }));
    assert.match(plain(other), /Peça a um administrador para escolher a conta/);
    const held = await open(Invoicing, invoicingProps({ receiving: 'holds_client_money' }));
    assert.match(plain(held), /guarda dinheiro de clientes que ainda não foi repassado/);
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
    await fill(field('Número da conta', dialog()), '12345-x');
    await act(() => dialog().querySelector('input[type="checkbox"]').click());
    await submit();
    const [method, address, data] = takeCalls().at(-1);
    assert.deepEqual([method, address], ['put', '/erp/financeiro/contas/1/recebimento']);
    assert.deepEqual([data.account_number, data.shown_on_invoices], ['12345-X', true]);
});

const STANDING = [
    { id: 2, versions: [1, 2], fee_kind: 'contratual_fixo', amount_cents: '700000', success_bps: null, client: null },
    { id: 3, versions: [3], fee_kind: 'exito', amount_cents: null, success_bps: 2000, client: 'Clara Sato' },
];
const ticks = (container) => [...container.querySelectorAll('input[name="replaced_versions[]"]')];
const ticked = (container) => ticks(container).map(({ value, checked }) => [value, checked]);

await test('with more than one fee in force the person ticks which of them the new one replaces', async () => {
    const page = { ...casePage({ billed_cents: '100000' }), agreements: [AGREEMENT], standing_fees: STANDING };
    const container = await open(Fees, page);
    await press('Nova versão do acordo', container);
    assert.match(plain(container), /Há mais de um honorário combinado neste processo/);
    assert.deepEqual(ticked(container), [], 'only when it replaces something');
    const answer = field('E o valor combinado antes?', container);
    assert.deepEqual(options(answer), ['Escolha uma opção', 'Substitui um ou mais deles', 'Soma a todos eles']);
    await fill(answer, 'substitui');
    assert.deepEqual(ticked(container), [
        ['2', false],
        ['3', false],
    ]);
    const [fixed, success] = ticks(container).map((box) => plain(box.closest('label')));
    assert.equal(fixed, 'Contratual fixo, R$ 7.000,00 · versões 1 e 2');
    assert.equal(success, 'Êxito, 20% · versão 3 · de Clara Sato');
    assert.match(plain(container), /o que já foi cobrado dele \(R\$ 1\.000,00\) conta como parte do novo/);
    await fill(answer, 'soma');
    assert.deepEqual(ticked(container), []);
});

await test('with one fee in force nothing is ticked, and a stored list is told', async () => {
    const page = { ...casePage({}), agreements: [AGREEMENT], standing_fees: STANDING.slice(0, 1) };
    const one = await open(Fees, page);
    await press('Nova versão do acordo', one);
    const answer = field('E o valor combinado antes?', one);
    assert.deepEqual(options(answer), ['Escolha uma opção', 'Substitui o valor anterior', 'Soma ao anterior']);
    await fill(answer, 'substitui');
    assert.deepEqual(ticked(one), []);

    const third = { ...AGREEMENT, id: 23, version: 3, adds_to_previous: false, replaced_versions: [1, 2] };
    const stored = await open(Fees, { ...page, agreements: [third, AGREEMENT] });
    assert.match(plain(stored), /Substitui as versões 1 e 2/);
});

await test('a version from before the question has the same list for its answer', async () => {
    const second = { ...AGREEMENT, id: 22, version: 4 };
    const plan = { missing: ['sem_resposta'], unanswered_version: 4, earlier_fees: STANDING };
    const container = await open(Fees, { ...casePage(plan), agreements: [second, AGREEMENT] });
    await fill(field('E o valor combinado antes?', container), 'substitui');
    assert.equal(ticks(container).length, 2);
});
