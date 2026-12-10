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
        rbt12: 'RBT12 (receita dos 12 meses anteriores)',
        rbt12Source: {
            calculado: 'calculada',
            informado: 'informada no perfil',
            proporcional: 'proporcional (sem histórico: receita do mês × 12)',
        } as Record<string, string>,
        simples: 'Faixa {bracket} do Anexo {annex} — alíquota nominal {nominal}, alíquota efetiva {effective}',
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
        pis: 'PIS',
        cofins: 'COFINS',
        iss: 'ISS',
    } as Record<string, string>,
    emptyLines: 'Nenhum tributo calculado automaticamente para este regime.',
    warnings: {
        acima_limite_simples:
            'A receita dos últimos 12 meses ultrapassa o limite do Simples Nacional (R$ 4,8 milhões). A estimativa usa a última faixa; confirme o enquadramento com seu contador.',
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
            'Deixe em branco para calcular pelos 12 meses anteriores. O valor informado vale só para o mês indicado.',
        presumidoTitle: 'Lucro Presumido',
        presumption: 'Presunção de lucro (%)',
        irpj: 'IRPJ (%)',
        irpjAdditional: 'Adicional de IRPJ (%)',
        irpjThreshold: 'Limite mensal do adicional (R$)',
        csll: 'CSLL (%)',
        pis: 'PIS (%)',
        cofins: 'COFINS (%)',
        issTitle: 'ISS',
        issMode: 'Cálculo do ISS',
        issModes: {
            aliquota: 'Alíquota sobre a receita',
            fixo_profissional: 'Valor fixo por profissional (sociedade uniprofissional)',
        } as Record<string, string>,
        issRate: 'Alíquota do ISS (%)',
        issFixed: 'ISS fixo por profissional (R$)',
        issProfessionals: 'Profissionais habilitados',
        dueTitle: 'Vencimentos (dia do mês seguinte)',
        dasDay: 'DAS',
        darfDay: 'DARF (PIS/COFINS/IRPJ/CSLL)',
        issDay: 'ISS',
        dueNote:
            'Quando o dia cai em sábado ou domingo, o vencimento é antecipado para a sexta-feira. Feriados não são considerados.',
        withholdingTitle: 'Retenções padrão por tipo de cliente',
        withholdingNote:
            'Informativo: a emissão de faturas continua aplicando as regras próprias (IRRF 1,5%, CSRF 4,65% e ISS retido) e a apuração creditará as retenções efetivamente registradas nas faturas.',
        clientTypes: {
            pessoa_juridica: 'Pessoa jurídica',
            pessoa_fisica: 'Pessoa física',
            orgao_publico: 'Órgão público',
        } as Record<string, string>,
        irrf: 'IRRF (%)',
        csrf: 'CSRF (%)',
        issRetido: 'ISS retido pelo cliente',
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
