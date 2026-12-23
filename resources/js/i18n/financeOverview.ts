/** "Finanças", the management overview (#438). */
const many = (count: number, one: string, more: string) => (count === 1 ? `1 ${one}` : `${count} ${more}`);

export const financeOverviewText = {
    title: 'Finanças',
    summary: (today: string, forecast: string, date: string) =>
        `${today} em caixa hoje, ${forecast} previstos para ${date}`,
    figures: 'Situação do escritório',
    cash: 'Caixa hoje',
    cashHint: 'Sem valores de terceiros',
    receivable: 'A receber',
    payable: 'A pagar',
    overdueHint: (amount: string) => `${amount} vencidos`,
    nothingOverdue: 'Nada vencido',
    result: (month: string) => `Resultado de ${month}`,
    resultHint: (recognition: string, income: string, expense: string) =>
        `Regime de ${recognition === 'caixa' ? 'caixa' : 'competência'}: ${income} de receitas, ${expense} de despesas`,
    today: 'Para resolver agora',
    payablesOverdue: (count: number) => many(count, 'conta a pagar vencida', 'contas a pagar vencidas'),
    payablesSoon: (count: number) => many(count, 'conta a pagar vence', 'contas a pagar vencem'),
    payablesSoonDetail: (date: string) => `Até ${date}`,
    receivablesOverdue: (count: number) => many(count, 'título a receber vencido', 'títulos a receber vencidos'),
    receivablesOverdueDetail: 'Cobrar os clientes em atraso',
    lines: (count: number) => many(count, 'linha do extrato sem conciliação', 'linhas do extrato sem conciliação'),
    allClear: 'Nada pendente: sem vencidos, sem contas a pagar nos próximos 7 dias e nenhum extrato por conciliar.',
    aging: 'Inadimplência',
    agingLink: 'Ver clientes',
    agingEmpty: 'Nenhum cliente em atraso.',
    forecast: 'Caixa previsto',
    forecastLink: 'Fluxo de caixa',
    lateCounted: 'A previsão conta os vencidos dos últimos 30 dias:',
    lateOlder: 'Os mais antigos ficam de fora.',
    forecastFilter: 'Só o que entra na previsão',
    lateAnd: ' e ',
    lateSide: (amount: string, kind: string) => `${amount} a ${kind}`,
    lateNone: 'Os vencidos há mais de 30 dias não entram na previsão.',
    forecastEmpty: 'Nenhum movimento neste período. Cadastre contas a pagar e a receber para ver a previsão.',
    forecastAction: 'Ir para contas a pagar e receber',
};
