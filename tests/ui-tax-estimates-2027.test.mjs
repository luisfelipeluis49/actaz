// Tax estimates from 2027 on /erp/adm/impostos and /erp/adm/impostos/config (#473 Part 2).
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { bundle } from './support/bundle.mjs';
import { installDom, mount } from './support/dom.mjs';
import { setPage } from './support/inertia-stub.mjs';
import { taxSettingsProps } from './support/tax-settings-props.mjs';

installDom();
const React = await import('react');
const alias = { '@inertiajs/react': 'tests/support/inertia-adm-stub.mjs' };
const load = async (path, name) =>
    (await bundle(`resources/js/pages/Erp/Adm/Impostos/${path}`, `ui-473-p2-${name}`, alias)).default;

const ImpostosIndex = await load('Index.tsx', 'index');
const ImpostosConfig = await load('Config.tsx', 'config');

const spaces = (text) => text.replaceAll('\u00a0', ' ');

async function render(Page, props) {
    installDom();
    setPage({ url: '/erp/adm/impostos', props: { auth: { user: { id: 1, name: 'Ana' }, permissions: [] } } });
    return mount(React.createElement(Page, { firm: { name: 'Escritório' }, ...props }));
}

const BASE_COMPUTATION = {
    period: '2027-06',
    regime: 'lucro_presumido',
    basis: 'caixa',
    profile_revision: 1,
    gross_revenue_cents: '1000000',
    rbt12: null,
    simples: null,
    lines: [],
    credits: { irrf_cents: '0', csll_cents: '0', csrf_cents: '0', iss_cents: '0' },
    estimated_cents: '0',
    credits_applied_cents: '0',
    net_due_cents: '0',
    excess_credit_cents: '0',
    warnings: [],
};

const indexProps = (extra) => ({
    month: '2027-06',
    current_month: '2027-10',
    fiscal: { regime: 'lucro_presumido', reg_ap_ibscbs_sn: null },
    computation: BASE_COMPUTATION,
    computed_sha256: 'a'.repeat(64),
    profile_revision: 1,
    confirmations: [],
    selected: null,
    can_manage: true,
    can_export: true,
    can_confirm: true,
    can_open_settings: true,
    rules_start: '2027-03-01',
    disclaimer: 'Estimativa — confirme com seu contador.',
    ...extra,
});

await test('months before tax_start show not-calculated and follow the moved start date', async () => {
    for (const [rulesStart, expectedDate] of [
        ['2027-03-01', '01/03/2027'],
        ['2027-05-01', '01/05/2027'],
    ]) {
        const view = await render(
            ImpostosIndex,
            indexProps({
                month: '2027-02',
                rules_start: rulesStart,
                can_confirm: false,
                computation: { ...BASE_COMPUTATION, period: '2027-02', not_calculated: 'antes_do_inicio' },
            }),
        );
        const text = spaces(view.container.textContent);
        assert.match(text, new RegExp(`a partir de ${expectedDate}`));
        assert.match(text, /Não calculado/);
        assert.match(text, /Só um mês calculado pode ser conferido/);
        assert.doesNotMatch(text, /PIS|COFINS|4,65%/);
        await view.unmount();
    }
});

await test('lucro presumido 2027 shows CBS, IBS, CSLL credit separate from IRRF, and no PIS/COFINS', async () => {
    const view = await render(
        ImpostosIndex,
        indexProps({
            computation: {
                ...BASE_COMPUTATION,
                credits: { irrf_cents: '15000', csll_cents: '10000', csrf_cents: '0', iss_cents: '46737' },
                estimated_cents: '188805',
                credits_applied_cents: '71737',
                net_due_cents: '117068',
                lines: [
                    {
                        tribute: 'irpj',
                        base_cents: '320000',
                        rate_ppm: 150000,
                        estimated_cents: '48000',
                        credit_cents: '15000',
                        net_due_cents: '33000',
                        excess_credit_cents: '0',
                        due_on: '2027-07-23',
                    },
                    {
                        tribute: 'csll',
                        base_cents: '320000',
                        rate_ppm: 90000,
                        estimated_cents: '28800',
                        credit_cents: '10000',
                        net_due_cents: '18800',
                        excess_credit_cents: '0',
                        due_on: '2027-07-23',
                    },
                    {
                        tribute: 'cbs',
                        base_cents: '887995',
                        rate_ppm: 72800,
                        estimated_cents: '64646',
                        credit_cents: '0',
                        net_due_cents: '64646',
                        excess_credit_cents: '0',
                        due_on: '2027-07-30',
                    },
                    {
                        tribute: 'ibs',
                        base_cents: '887995',
                        rate_ppm: 700,
                        estimated_cents: '622',
                        credit_cents: '0',
                        net_due_cents: '622',
                        excess_credit_cents: '0',
                        due_on: '2027-07-30',
                    },
                    {
                        tribute: 'iss',
                        base_cents: '934732',
                        rate_ppm: 50000,
                        estimated_cents: '46737',
                        credit_cents: '46737',
                        net_due_cents: '0',
                        excess_credit_cents: '0',
                        due_on: '2027-07-09',
                    },
                ],
                warnings: ['cbs_ibs_sem_creditos', 'irpj_csll_base', 'irpj_csll_trimestral'],
            },
        }),
    );
    const text = spaces(view.container.textContent);
    for (const expected of [
        'IRRF: R$ 150,00',
        'CSLL retida: R$ 100,00',
        'ISS retido: R$ 467,37',
        'CBS',
        'IBS',
        'R$ 1.170,68',
    ]) {
        assert.ok(text.includes(expected), `${expected}: ${text}`);
    }
    assert.doesNotMatch(text, /PIS|COFINS|4,65%|CSRF/);
    assert.match(
        text,
        /sobre toda a receita, com a CBS e o IBS incluídos.*consulta formal.*Cosit.*Justiça.*abril de 2027/,
    );
    await view.unmount();
});

await test('lucro real displays revenue and withheld credits summary cleanly, and hides R$ 0,00 when not calculated', async () => {
    const view = await render(
        ImpostosIndex,
        indexProps({
            fiscal: { regime: 'lucro_real_manual', reg_ap_ibscbs_sn: null },
            computation: {
                ...BASE_COMPUTATION,
                regime: 'lucro_real_manual',
                credits: { irrf_cents: '15000', csll_cents: '10000', csrf_cents: '0', iss_cents: '0' },
                warnings: ['apuracao_manual'],
            },
        }),
    );
    const text = spaces(view.container.textContent);
    assert.ok(text.includes('IRRF: R$ 150,00'), text);
    assert.ok(text.includes('CSLL retida: R$ 100,00'), text);
    assert.ok(text.includes('Nenhum tributo calculado automaticamente para este regime.'), text);
    await view.unmount();

    const early = await render(
        ImpostosIndex,
        indexProps({
            month: '2027-02',
            can_confirm: false,
            fiscal: { regime: 'lucro_real_manual', reg_ap_ibscbs_sn: null },
            computation: {
                ...BASE_COMPUTATION,
                period: '2027-02',
                regime: 'lucro_real_manual',
                not_calculated: 'antes_do_inicio',
                credits: { irrf_cents: '0', csll_cents: '0', csrf_cents: '0', iss_cents: '0' },
            },
        }),
    );
    const earlyText = spaces(early.container.textContent);
    assert.doesNotMatch(earlyText, /Retenções no período|IRRF: R\$ 0,00/);
    await early.unmount();
});

await test('a Simples firm is told what it had not received by the end of 2026', async () => {
    const cases = [
        ['700000', true, /está no regime de caixa.*O ActaZ registra R\$ 7\.000,00/],
        ['700000', false, /Se em 2026 o escritório apurava.*R\$ 7\.000,00/],
        ['0', true, /O ActaZ não encontra valores nessa situação/],
    ];
    for (const [cents, cashBasis, expected] of cases) {
        const view = await render(
            ImpostosIndex,
            indexProps({
                month: '2026-12',
                can_confirm: false,
                fiscal: { regime: 'simples_nacional', reg_ap_ibscbs_sn: '1' },
                computation: { ...BASE_COMPUTATION, regime: 'simples_nacional', not_calculated: 'antes_do_inicio' },
                unreceived_2026: { cents, cash_basis: cashBasis, das_due_on: '2027-01-20' },
            }),
        );
        const text = spaces(view.container.textContent);
        assert.match(text, expected);
        assert.match(text, /vencimento em 20\/01\/2027 \(Resolução CGSN 140\/2018, art\. 144-C\)/);
        await view.unmount();
    }
});

await test('lucro presumido says what part of the month has a higher presumption', async () => {
    const view = await render(
        ImpostosIndex,
        indexProps({
            computation: {
                ...BASE_COMPUTATION,
                presumption_increase: { excess_cents: '25000000', irpj_percent: 20, csll_percent: 10 },
                warnings: ['presuncao_majorada', 'presuncao_ajuste_anual'],
            },
        }),
    );
    const text = spaces(view.container.textContent);
    assert.match(text, /acima do limite: R\$ 250\.000,00.*aumenta 20% no IRPJ e 10% na CSLL/);
    assert.match(text, /já inclui o aumento/);
    assert.match(text, /art\. 15, § 5º/);
    assert.doesNotMatch(text, /não inclui esse aumento/);
    await view.unmount();
});

await test('config displays the 30% CBS/IBS reduction status and leads to its place', async () => {
    for (const [status, expected] of [
        ['reduzida_30', 'redução de 30% confirmada (CST 200 / 200052)'],
        ['reduzida_pendente', 'redução de 30% pendente de confirmação dos cinco requisitos'],
        ['cheia', 'alíquota cheia (CST 000 / 000001)'],
        [null, 'não informado (obrigatório para estimar CBS e IBS)'],
    ]) {
        const config = await render(ImpostosConfig, taxSettingsProps({ fiscal: { ibscbs_reduction: status } }));
        const { container } = config;
        assert.ok(spaces(container.querySelector('#perfil').textContent).includes(expected), String(status));
        assert.ok(container.querySelector('#perfil a[href="#nfse-ibscbs"]'));
        await config.unmount();
    }
});

await test('simples nacional handles all three regApIBSCBSSN options on report and config', async () => {
    const cases = [
        {
            option: '1',
            notCalculated: undefined,
            reportText: 'Opção 1 — IBS e CBS dentro do DAS',
            configText: 'Opção 1 — IBS e CBS dentro do DAS',
        },
        {
            option: '2',
            notCalculated: 'simples_ibs_fora_do_das',
            reportText: 'opção 2 — CBS no DAS, IBS no regime regular',
            configText: 'Opção 2 — CBS no DAS e IBS fora (regime regular)',
        },
        {
            option: '3',
            notCalculated: 'simples_ibscbs_fora_do_das',
            reportText: 'opção 3 — regime regular',
            configText: 'Opção 3 — IBS e CBS fora do DAS (regime regular)',
        },
        {
            option: null,
            notCalculated: undefined,
            reportText: 'A estimativa considera CBS e IBS dentro do DAS.',
            configText: 'Não informada (estimativa considera tudo no DAS)',
        },
    ];
    for (const item of cases) {
        const report = await render(
            ImpostosIndex,
            indexProps({
                fiscal: { regime: 'simples_nacional', reg_ap_ibscbs_sn: item.option },
                can_confirm: !item.notCalculated,
                computation: {
                    ...BASE_COMPUTATION,
                    regime: 'simples_nacional',
                    basis: 'competencia',
                    not_calculated: item.notCalculated,
                    warnings: item.option === null ? ['simples_opcao_nao_informada'] : [],
                    lines: item.notCalculated
                        ? []
                        : [
                              {
                                  tribute: 'das',
                                  base_cents: '1000000',
                                  rate_ppm: 45000,
                                  estimated_cents: '45000',
                                  credit_cents: '0',
                                  net_due_cents: '45000',
                                  excess_credit_cents: '0',
                                  due_on: '2027-07-20',
                              },
                          ],
                },
            }),
        );
        assert.ok(spaces(report.container.textContent).includes(item.reportText), String(item.option));
        await report.unmount();

        const fiscal = {
            regime: 'simples_nacional',
            tax_regime: 'simples_nacional',
            reg_ap_ibscbs_sn: item.option,
        };
        const config = await render(ImpostosConfig, taxSettingsProps({ fiscal }));
        const configText = spaces(config.container.querySelector('#perfil').textContent);
        assert.ok(configText.includes(item.configText), String(item.option));
        assert.doesNotMatch(configText, /PIS|COFINS|4,65%/);
        await config.unmount();
    }
});

await test('a historical pre-2027 confirmed snapshot remains readable with PIS, COFINS and legacy credits', async () => {
    const oldComputed = {
        ...BASE_COMPUTATION,
        period: '2026-11',
        credits: { irrf_cents: '15000', csrf_cents: '46500', iss_cents: '0' },
        estimated_cents: '36500',
        credits_applied_cents: '36500',
        net_due_cents: '0',
        lines: [
            {
                tribute: 'pis',
                base_cents: '1000000',
                rate_ppm: 6500,
                estimated_cents: '6500',
                credit_cents: '6500',
                net_due_cents: '0',
                excess_credit_cents: '0',
                due_on: '2026-12-25',
            },
            {
                tribute: 'cofins',
                base_cents: '1000000',
                rate_ppm: 30000,
                estimated_cents: '30000',
                credit_cents: '30000',
                net_due_cents: '0',
                excess_credit_cents: '0',
                due_on: '2026-12-25',
            },
        ],
    };
    const view = await render(
        ImpostosIndex,
        indexProps({
            month: '2026-11',
            can_confirm: false,
            fiscal: { regime: 'simples_nacional', reg_ap_ibscbs_sn: '2' },
            computation: { ...BASE_COMPUTATION, period: '2026-11', not_calculated: 'antes_do_inicio' },
            unreceived_2026: { cents: '700000', cash_basis: true, das_due_on: '2027-01-20' },
            selected: {
                row: {
                    id: 9,
                    sequence: 1,
                    period: '2026-11',
                    computed_sha256: 'b'.repeat(64),
                    net_due_cents: '0',
                    confirmed_by: 'Ana',
                    confirmed_at: '05/12/2026 10:00',
                },
                computed: oldComputed,
            },
        }),
    );
    const text = spaces(view.container.textContent);
    assert.ok(text.includes('Você está vendo a cópia conferida nº 1, imutável.'), text);
    assert.ok(text.includes('PIS'), text);
    assert.ok(text.includes('COFINS'), text);
    assert.ok(text.includes('PIS/COFINS/CSLL (regra anterior): R$ 465,00'), text);
    // The total of 2026 is worked out today, so it stays off an immutable copy.
    assert.doesNotMatch(text, /art\. 144-C/);
    await view.unmount();

    const oldSimples = await render(
        ImpostosIndex,
        indexProps({
            month: '2026-11',
            can_confirm: false,
            fiscal: { regime: 'simples_nacional', reg_ap_ibscbs_sn: '2' },
            computation: {
                ...BASE_COMPUTATION,
                period: '2026-11',
                regime: 'simples_nacional',
                not_calculated: 'antes_do_inicio',
            },
            selected: {
                row: {
                    id: 10,
                    sequence: 1,
                    period: '2026-11',
                    computed_sha256: 'c'.repeat(64),
                    net_due_cents: '45000',
                    confirmed_by: 'Ana',
                    confirmed_at: '05/12/2026 10:00',
                },
                computed: { ...BASE_COMPUTATION, period: '2026-11', regime: 'simples_nacional', basis: 'competencia' },
            },
        }),
    );
    assert.doesNotMatch(spaces(oldSimples.container.textContent), /Opção 2 — CBS no DAS/);
    await oldSimples.unmount();

    const unknown = await render(
        ImpostosIndex,
        indexProps({
            can_confirm: false,
            computation: { ...BASE_COMPUTATION, not_calculated: 'motivo_desconhecido' },
        }),
    );
    assert.ok(spaces(unknown.container.textContent).includes('motivo_desconhecido'));
    await unknown.unmount();
});

await test('on the cash basis the page says which taxes follow the money and which the services', async () => {
    const taxLine = (tribute) => ({
        tribute,
        base_cents: '100000',
        rate_ppm: 50000,
        estimated_cents: '5000',
        credit_cents: '0',
        net_due_cents: '5000',
        excess_credit_cents: '0',
        due_on: '2027-07-09',
    });
    const computation = { ...BASE_COMPUTATION, lines: ['irpj', 'csll', 'cbs', 'ibs', 'iss'].map(taxLine) };
    const cash = await render(
        ImpostosIndex,
        indexProps({ computation: { ...computation, services_cents: '2500000' } }),
    );
    const text = spaces(cash.container.textContent);
    assert.match(text, /Recebido no mês, com os impostos retidosR\$ 10\.000,00/);
    assert.match(text, /Serviços do mêsR\$ 25\.000,00/);
    assert.match(text, /IRPJ e CSLL são calculados sobre o que o escritório recebeu/);
    const basis = [...cash.container.querySelectorAll('tbody th')].map((cell) => cell.textContent);
    assert.deepEqual(basis, [
        'IRPJsobre o recebido no mês',
        'CSLLsobre o recebido no mês',
        'CBSsobre os serviços do mês',
        'IBSsobre os serviços do mês',
        'ISSsobre os serviços do mês',
    ]);
    await cash.unmount();

    const fixed = [...computation.lines.slice(0, 4), { ...taxLine('iss'), base_cents: '0', rate_ppm: 0 }];
    const perPerson = await render(
        ImpostosIndex,
        indexProps({ computation: { ...computation, lines: fixed, services_cents: '2500000' } }),
    );
    const said = spaces(perPerson.container.textContent);
    assert.match(said, /ISSvalor fixo por profissional/);
    assert.match(said, /CBS e IBS são calculados sobre os serviços .* O ISS é um valor fixo por profissional\./);
    assert.doesNotMatch(said, /CBS, IBS e ISS são calculados/);
    await perPerson.unmount();
    const other = await render(ImpostosIndex, indexProps({ computation }));
    assert.doesNotMatch(other.container.textContent, /sobre os serviços do mês|sobre o recebido no mês/);
    await other.unmount();
});

await test('on the cash basis the month that has not ended says "até hoje"', async () => {
    const label = async (computation, month) => {
        const props = indexProps({ month, computation: { ...BASE_COMPUTATION, ...computation } });
        const view = await render(ImpostosIndex, props);
        const said = view.container.querySelector('dl dt').textContent;
        await view.unmount();
        return said;
    };
    const twoAmounts = { services_cents: '2500000' };
    assert.equal(await label(twoAmounts, '2027-10'), 'Recebido no mês até hoje, com os impostos retidos');
    assert.equal(await label(twoAmounts, '2027-06'), 'Recebido no mês, com os impostos retidos');
    assert.equal(await label({}, '2027-10'), 'Receita bruta do mês até hoje');
    assert.equal(await label({ basis: 'competencia' }, '2027-10'), 'Receita bruta do mês');
});

await test('a notice about a missing answer leads to the field, for who may open the settings', async () => {
    const places = {
        sem_aliquota_iss: '#iss',
        sem_resposta_reducao: '#nfse-ibscbs',
        iss_fixo_sem_valor: '#perfil/iss_fixed_per_professional_brl',
    };
    const fixLink = (view) => view.container.querySelector('a[href*="/config#"]');
    for (const [reason, place] of Object.entries(places)) {
        const computation = { ...BASE_COMPUTATION, not_calculated: reason };
        const view = await render(ImpostosIndex, indexProps({ computation }));
        assert.equal(fixLink(view).getAttribute('href'), `/erp/adm/impostos/config${place}`);
        await view.unmount();
        const reader = await render(ImpostosIndex, indexProps({ computation, can_open_settings: false }));
        assert.equal(Boolean(fixLink(reader)), false);
        await reader.unmount();
    }
});

await test('the field takes the focus when its part has finished opening', async () => {
    const elements = window.HTMLElement.prototype;
    const focus = Object.getOwnPropertyDescriptor(elements, 'focus');
    let hidden = 3;
    elements.focus = function (options) {
        if (this.id !== 'nfse-ibscbs' || hidden-- <= 0) focus.value.call(this, options);
    };
    window.location.hash = '#nfse-ibscbs';
    const props = taxSettingsProps({ nfse_settings: { op_simp_nac: '1' } });
    const view = await mount(React.createElement(ImpostosConfig, props));
    await new Promise((resolve) => setTimeout(resolve, 150));
    assert.equal(document.activeElement.id, 'nfse-ibscbs');
    Object.defineProperty(elements, 'focus', focus);
    window.location.hash = '';
    await view.unmount();
});

await test('the page scrolls to the field again after Inertia went to the top, and only once', async () => {
    const elements = window.HTMLElement.prototype;
    const scroll = Object.getOwnPropertyDescriptor(elements, 'scrollIntoView');
    const seen = [];
    elements.scrollIntoView = function () {
        seen.push(this.id);
    };
    const navigated = async () => {
        document.dispatchEvent(new window.Event('inertia:navigate'));
        await new Promise((resolve) => setTimeout(resolve, 5));
    };
    window.location.hash = '#perfil/rbt12_override_brl';
    const view = await mount(React.createElement(ImpostosConfig, taxSettingsProps({ can_manage_profile: true })));
    await new Promise((resolve) => setTimeout(resolve, 5));
    seen.length = 0;
    await navigated();
    assert.deepEqual(seen, ['rbt12_override_brl']);
    await navigated();
    assert.equal(seen.length, 1, 'a later save keeps the place');
    // On a click inside the page only the address changes, and Inertia goes to the top in a timer as well.
    setTimeout(() => seen.push('top'));
    window.dispatchEvent(new window.Event('hashchange'));
    await new Promise((resolve) => setTimeout(resolve, 5));
    assert.deepEqual(seen.slice(1), ['top', 'rbt12_override_brl']);
    await view.unmount();
    if (scroll) Object.defineProperty(elements, 'scrollIntoView', scroll);
    else delete elements.scrollIntoView;
    window.location.hash = '';
});

await test('a part that is higher than the window is shown from its top', async () => {
    const elements = window.HTMLElement.prototype;
    const before = Object.getOwnPropertyDescriptors(elements);
    const seen = [];
    elements.scrollIntoView = function (options) {
        seen.push([this.id, options.block]);
    };
    elements.getBoundingClientRect = function () {
        return { height: this.id === 'nfse' ? window.innerHeight + 1 : 40 };
    };
    for (const hash of ['#nfse-simples', '#perfil/rbt12_override_brl']) {
        window.location.hash = hash;
        const view = await mount(React.createElement(ImpostosConfig, taxSettingsProps({ can_manage_profile: true })));
        await view.unmount();
    }
    for (const name of ['scrollIntoView', 'getBoundingClientRect']) {
        if (before[name]) Object.defineProperty(elements, name, before[name]);
        else delete elements[name];
    }
    window.location.hash = '';
    assert.deepEqual(new Map(seen).get('nfse'), 'start');
    assert.deepEqual(new Map(seen).get('rbt12_override_brl'), 'center');
});

await test('the settings open the part that the address names, and say who changes the rest', async () => {
    const open = async (hash, props) => {
        await (await render(ImpostosConfig, taxSettingsProps(props))).unmount();
        window.location.hash = hash;
        return mount(React.createElement(ImpostosConfig, taxSettingsProps(props)));
    };
    const presumido = { nfse_settings: { op_simp_nac: '1' } };
    const field = await open('#nfse-ibscbs', presumido);
    assert.equal(field.container.querySelector('details').open, true);
    assert.equal(document.activeElement.id, 'nfse-ibscbs');
    await field.unmount();
    // That question is not asked yet: the link still leads to the part it is in.
    const part = await open('#nfse-ibscbs', {});
    assert.equal(document.activeElement.id, 'nfse');
    await part.unmount();
    // A field of the profile, and the part it is in for a person who may not change it.
    for (const [allowed, id] of [
        [true, 'rbt12_override_brl'],
        [false, 'perfil'],
    ]) {
        const profile = await open('#perfil/rbt12_override_brl', { can_manage_profile: allowed });
        assert.equal(document.activeElement.id, id);
        await profile.unmount();
    }

    const finance = await open('', { is_admin: false, can_manage_profile: false, profile: null, nfse: null });
    const text = finance.container.textContent;
    assert.match(text, /Só um administrador do escritório altera a emissão de NFS-e/);
    assert.match(text, /vencimentos são alterados por quem pode gerir os impostos/);
    assert.equal(
        finance.container.querySelectorAll('#regime form, #iss form, #perfil form, #nfse form').length,
        2,
        'the regime and the ISS',
    );
    await finance.unmount();
});

await test('a closed month shows the stored estimate, the way to the closing and no button to confirm', async () => {
    const closed = await render(
        ImpostosIndex,
        indexProps({ month_closed: true, stored_estimate: true, can_confirm: false }),
    );
    const said = spaces(closed.container.textContent);
    assert.match(said, /Este mês está fechado\. Estes são os valores guardados no fechamento\./);
    assert.match(said, /a estimativa não muda e não precisa de nova conferência/);
    const link = [...closed.container.querySelectorAll('a')].find((a) => a.textContent === 'Ver o fechamento');
    assert.equal(link.getAttribute('href'), '/erp/financeiro/fechamento?month=2027-06');
    await closed.unmount();
    const live = await render(ImpostosIndex, indexProps({ month_closed: false }));
    assert.doesNotMatch(live.container.textContent, /Este mês está fechado/);
    await live.unmount();
});

await test('a month that was closed without an estimate says so, and shows no amounts', async () => {
    const closed = await render(
        ImpostosIndex,
        indexProps({ month_closed: true, stored_estimate: true, computation: null, computed_sha256: null }),
    );
    const said = spaces(closed.container.textContent);
    assert.match(said, /não havia estimativa de impostos para o escritório quando ele foi fechado/);
    assert.doesNotMatch(said, /R\$|não se aplicam/);
    assert.ok(closed.container.querySelector('input[type="month"], select'), 'another month can be chosen');
    await closed.unmount();
});
