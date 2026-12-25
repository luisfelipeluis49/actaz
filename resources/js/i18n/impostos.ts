// pt-BR strings for the taxes module ("Impostos", #72, ADR 0072). Estimates only.

export const impostosPtBR = {
    pageTitle: 'Impostos',
    configTitle: 'Perfil tributário',
    disclaimer: 'Estimativa — confirme com seu contador.',
    intro: 'Estimativa mensal dos tributos sobre a receita do escritório, calculada com os dados do financeiro. Não substitui a apuração oficial, não emite guias e não transmite nada a órgãos públicos.',
    notApplicable:
        'Os impostos do escritório não se aplicam a advogado autônomo (Carnê-Leão). Consulte o livro-caixa em Finanças.',
    month: 'Mês',
    show: 'Ver',
    regime: {
        simples_nacional: 'Simples Nacional',
        lucro_presumido: 'Lucro Presumido',
        lucro_real_manual: 'Lucro Real (apuração manual)',
    } as Record<string, string>,
    basis: {
        caixa: 'Regime de caixa (valores recebidos)',
        competencia: 'Regime de competência (faturas emitidas)',
    } as Record<string, string>,
    summary: {
        revenue: 'Receita bruta do mês',
        estimated: 'Tributos estimados',
        credits: 'Retenções creditadas',
        net: 'Líquido a pagar',
        excess: 'Crédito excedente (não compensado automaticamente)',
        rbt12: 'RBT12 (receita de 12 meses, sem o mês anterior a este)',
        rbt12Source: {
            calculado: 'calculada',
            informado: 'informada no perfil',
            proporcional: 'proporcional (sem histórico: receita do mês × 12)',
        } as Record<string, string>,
        notCalculated: 'Não calculado',
        simples: 'Faixa {bracket} do Anexo {annex} — alíquota nominal {nominal}, alíquota efetiva {effective}',
        creditsBreakdown: {
            title: 'Retenções no período',
            irrf: 'IRRF',
            csll: 'CSLL retida',
            iss: 'ISS retido',
            csrfLegacy: 'PIS/COFINS/CSLL (regra anterior)',
        },
    },
    simplesRegime: {
        label: 'IBS e CBS no Simples (2027+)',
        unset: 'Não informada (estimativa considera tudo no DAS)',
        options: {
            '1': 'Opção 1 — IBS e CBS dentro do DAS',
            '2': 'Opção 2 — CBS no DAS e IBS fora (regime regular)',
            '3': 'Opção 3 — IBS e CBS fora do DAS (regime regular)',
        } as Record<string, string>,
    },
    table: {
        tribute: 'Tributo',
        base: 'Base',
        rate: 'Alíquota',
        estimated: 'Estimado',
        credit: 'Retenções',
        net: 'A pagar',
        due: 'Vencimento',
    },
    tributes: {
        das: 'DAS (Simples Nacional)',
        irpj: 'IRPJ',
        irpj_adicional: 'Adicional de IRPJ',
        csll: 'CSLL',
        cbs: 'CBS',
        ibs: 'IBS',
        // Only in months confirmed before the rules of 2027.
        pis: 'PIS',
        cofins: 'COFINS',
        iss: 'ISS',
    } as Record<string, string>,
    /** Why a month has no estimate. */
    notCalculated: {
        antes_do_inicio: (start: string) =>
            `O ActaZ só calcula impostos de meses a partir de ${start}, quando começam a CBS e o IBS. Este mês não está calculado; confira os valores com seu contador.`,
        sem_aliquota_iss: () =>
            'Falta a alíquota de ISS da prefeitura. Informe em Faturamento, na "Configuração de ISS".',
        sem_resposta_reducao: () =>
            'Falta dizer se o escritório tem a redução de 30% de IBS e CBS. Informe em Faturamento, nas configurações de NFS-e.',
        ano_sem_aliquotas: () => 'O ActaZ ainda não tem as alíquotas deste ano, então este mês não está calculado.',
        iss_fixo_sem_valor: () =>
            'O escritório tem ISS fixo, mas falta o valor por profissional. Informe no perfil tributário.',
        simples_ibs_fora_do_das: () =>
            'O escritório escolheu recolher o IBS fora do DAS (opção 2 — CBS no DAS, IBS no regime regular), e o ActaZ não calcula essa opção com créditos de IBS. Confira os valores com seu contador.',
        simples_ibscbs_fora_do_das: () =>
            'O escritório escolheu recolher IBS e CBS fora do DAS (opção 3 — regime regular), e o ActaZ não calcula essa opção com créditos de IBS e CBS. Confira os valores com seu contador.',
    } as Record<string, (start: string) => string>,
    emptyLines: 'Nenhum tributo calculado automaticamente para este regime.',
    warnings: {
        acima_limite_simples:
            'A receita dos últimos 12 meses ultrapassa o limite do Simples Nacional (R$ 4,8 milhões). A estimativa usa a última faixa; confirme o enquadramento com seu contador.',
        acima_sublimite_simples:
            'A receita de 12 meses passa de R$ 3,6 milhões. Acima desse valor, ISS e IBS são pagos fora do DAS e não estão nesta estimativa.',
        simples_opcao_nao_informada:
            'A estimativa considera CBS e IBS dentro do DAS. Se o escritório escolheu pagar fora, informe em Faturamento, nas configurações de NFS-e.',
        simples_regime_caixa:
            'A partir de 2027, o Simples Nacional deixou de admitir o regime de caixa (Resoluções CGSN 190/2026 e 196/2026). Altere o reconhecimento de receita para competência em Finanças e confirme com seu contador.',
        cbs_ibs_sem_creditos:
            'CBS e IBS são calculados sobre os serviços do mês, mesmo que ainda não pagos. Os créditos das compras do escritório não são descontados, então o valor a pagar pode ser menor.',
        irpj_csll_base:
            'A base de IRPJ e CSLL inclui a CBS e o IBS das notas, porque nenhum ato oficial os retirou até agora. Confirme com seu contador.',
        presuncao_majorada:
            'A receita do trimestre passou de R$ 1,25 milhão. Acima desse valor a presunção de lucro aumenta 10% (LC 224/2025), e a estimativa não inclui esse aumento.',
        retencao_nao_calculada:
            'Há faturas sem o cálculo da retenção de PIS, COFINS e CSLL. Se o cliente reteve esses tributos, a receita e as retenções deste mês estão incompletas.',
        retencao_digitada:
            'Há faturas com valor de tributos federais retidos digitado à mão. Ele conta na receita, mas não entra nas retenções abatidas, porque o ActaZ não sabe quanto é de cada tributo. Confira o abatimento com seu contador.',
        rbt12_historico_curto:
            'Há menos de 12 meses de receita no sistema, então a RBT12 calculada pode estar abaixo da real. Informe a RBT12 no perfil tributário se necessário.',
        cpp_fora_do_das:
            'No Anexo IV a contribuição patronal previdenciária (CPP) é paga à parte e não está nesta estimativa.',
        irpj_csll_trimestral:
            'IRPJ e CSLL são apurados por trimestre; esta estimativa mensal aplica o adicional sobre R$ 20 mil por mês e os vencimentos são aproximados.',
        apuracao_manual:
            'Lucro Real exige apuração contábil: o sistema mostra a receita e as retenções, mas não calcula os tributos.',
    } as Record<string, string>,
    confirm: {
        title: 'Conferido',
        explain:
            'Marcar o mês como conferido guarda uma cópia imutável destes valores. Se os dados mudarem depois, é possível conferir de novo e a cópia anterior permanece.',
        submit: 'Marcar como conferido',
        notCalculated: 'Só um mês calculado pode ser conferido.',
        notEnded: 'O mês ainda não terminou: só meses encerrados podem ser conferidos.',
        none: 'Este mês ainda não foi conferido.',
        history: 'Conferências deste mês',
        entry: 'Conferência nº {n} — {by} em {at}',
        open: 'Abrir cópia',
        differs: 'Os valores atuais diferem da última conferência.',
        matches: 'Os valores atuais são iguais aos da última conferência.',
        viewing: 'Você está vendo a cópia conferida nº {n}, imutável.',
        backToLive: 'Voltar à estimativa atual',
    },
    exportCsv: 'Exportar CSV',
    configLink: 'Perfil tributário',
    back: 'Voltar à apuração',
    profile: {
        regimeTitle: 'Regime',
        regimeNote:
            'O regime tributário e o reconhecimento de receita são definidos em Finanças. Aqui ficam apenas alíquotas e vencimentos.',
        financeLink: 'Alterar regime em Finanças',
        simplesTitle: 'Simples Nacional',
        annex: 'Anexo',
        annexOptions: {
            III: 'Anexo III',
            IV: 'Anexo IV (advocacia)',
            V: 'Anexo V',
        } as Record<string, string>,
        rbt12: 'RBT12 informada (R$)',
        rbt12Month: 'Vale para o mês (AAAA-MM)',
        rbt12Hint:
            'Deixe em branco para calcular pela receita de 12 meses, sem o mês anterior ao da apuração. O valor informado vale só para o mês indicado.',
        simplesIbsCbs: (option: string | null) => {
            const label =
                (option ? impostosPtBR.simplesRegime.options[option] : undefined) ?? impostosPtBR.simplesRegime.unset;
            return `${impostosPtBR.simplesRegime.label}: ${label}. Altere em Faturamento, nas configurações de NFS-e.`;
        },
        presumidoTitle: 'Lucro Presumido',
        ibscbsReduction: (status: string | null) => {
            if (status === 'reduzida_30') {
                return 'IBS e CBS (2027+): redução de 30% confirmada (CST 200 / 200052). Altere em Faturamento, nas configurações de NFS-e.';
            }
            if (status === 'reduzida_pendente') {
                return 'IBS e CBS (2027+): redução de 30% pendente de confirmação dos cinco requisitos. Confirme em Faturamento, nas configurações de NFS-e.';
            }
            if (status === 'cheia') {
                return 'IBS e CBS (2027+): alíquota cheia (CST 000 / 000001). Altere em Faturamento, nas configurações de NFS-e.';
            }
            return 'IBS e CBS (2027+): não informado (obrigatório para estimar CBS e IBS). Informe em Faturamento, nas configurações de NFS-e.';
        },
        presumption: 'Presunção de lucro (%)',
        irpj: 'IRPJ (%)',
        irpjAdditional: 'Adicional de IRPJ (%)',
        irpjThreshold: 'Limite mensal do adicional (R$)',
        csll: 'CSLL (%)',
        issTitle: 'ISS',
        issRate: (rate: string | null) =>
            `Alíquota de ISS: ${rate ? `${rate}%` : 'não informada'}. Altere em Faturamento, na "Configuração de ISS".`,
        issIsFixed: 'O escritório tem ISS fixo. Altere em Faturamento, na "Configuração de ISS".',
        invoicingLink: 'Abrir Faturamento',
        issFixed: 'ISS fixo por profissional (R$)',
        issProfessionals: 'Profissionais habilitados',
        dueTitle: 'Vencimentos (dia do mês seguinte)',
        dasDay: 'DAS',
        darfDay: 'DARF (IRPJ/CSLL)',
        issDay: 'ISS',
        dueNote:
            'Quando o dia cai em sábado ou domingo, o vencimento é antecipado para a sexta-feira. CBS e IBS vencem no último dia útil do mês seguinte. Feriados não são considerados.',
        save: 'Salvar perfil',
        revision: 'Revisão',
    },
};

/** `45000` ppm → `4,50%`. */
export function formatPpm(ppm: number): string {
    const percent = ppm / 10_000;
    return `${percent.toLocaleString('pt-BR', { minimumFractionDigits: 2, maximumFractionDigits: 4 })}%`;
}

/** `500` bps → `5,00`. */
export function bpsToPercentInput(bps: number): string {
    return (bps / 100).toLocaleString('pt-BR', { minimumFractionDigits: 2, maximumFractionDigits: 2 });
}

/** `"150000"` cents → `1.500,00`. */
export function centsToBrlInput(cents: string | null | undefined): string {
    if (!cents) return '';
    const value = BigInt(cents);
    const whole = value / 100n;
    const fraction = (value % 100n).toString().padStart(2, '0');
    return `${whole.toLocaleString('pt-BR')},${fraction}`;
}

/** `2026-11` → `11/2026`. */
export function periodLabel(period: string): string {
    const [year, month] = period.split('-');
    return `${month}/${year}`;
}

/** `2026-12-20` → `20/12/2026`. */
export function shortDate(date: string | null): string {
    if (!date) return '—';
    const [year, month, day] = date.split('-');
    return `${day}/${month}/${year}`;
}
