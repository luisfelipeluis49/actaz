/** Approved work that cannot be billed yet (#519). */
export const blockedWorkText = {
    title: 'Falta algo para faturar',
    description:
        'Trabalho aprovado e honorários combinados que ainda não podem ir para uma fatura. Resolva o que falta e eles entram na fila.',
    activities: (count: number, time: string) => `${count === 1 ? '1 atividade' : `${count} atividades`} (${time})`,
    expenses: (count: number) => (count === 1 ? '1 despesa' : `${count} despesas`),
    fees: (count: number) => (count === 1 ? '1 honorário combinado' : `${count} honorários combinados`),
    notClient: 'Este contato ainda não é cliente.',
    askForClient: 'Peça a um administrador para torná-lo cliente.',
    makeClient: 'Tornar cliente',
    makeClientOf: (name: string) => `Tornar cliente: ${name}`,
    makeClientTitle: (name: string) => `Tornar ${name} cliente?`,
    makeClientDescription:
        'O contato passa de interessado a cliente, e o trabalho aprovado dos processos dele entra na fila de faturamento. Antes, o ActaZ verifica conflito de interesses. Nada é enviado a ele.',
    openContact: 'Abrir contato',
    makeClientFailed: 'O contato não foi alterado',
    noContact: 'O processo não tem cliente. Escolha um no cadastro do processo.',
    openCase: 'Abrir cadastro do processo',
    noReceipt: 'Falta o comprovante da despesa.',
    openExpenses: 'Abrir despesas do processo',
    /** `incurred`: the day of the expense, which tells it from others of the case. */
    undoneRefund: (incurred: string) =>
        `A parte contrária tinha reembolsado parte da despesa de ${incurred}, e esse reembolso foi desfeito depois da cobrança. Falta cobrar esta diferença do cliente.`,
    billDifference: 'Cobrar diferença',
    billDifferenceOf: (amount: string) => `Cobrar diferença de ${amount}`,
    billDifferenceHint: (amount: string, client: string | null) =>
        `Cria uma conta a receber de ${amount}${client ? ` de ${client}` : ''}, separada da fatura já emitida.`,
    differenceDue: 'Vencimento',
    createDifference: 'Criar conta a receber',
    giveUp: 'Não cobrar',
    giveUpOf: (amount: string) => `Não cobrar a diferença de ${amount}`,
    giveUpTitle: (amount: string) => `Não cobrar ${amount}?`,
    giveUpDescription: 'O escritório fica com este custo, e a diferença sai da lista. Não é possível desfazer.',
    giveUpFailed: 'A diferença não foi alterada',
    noPlan: 'Ninguém disse ainda quando cobrar este honorário.',
    differentPlan: 'As parcelas não somam o que falta cobrar deste honorário.',
    unanswered: 'O novo valor combinado não diz se substitui o anterior ou se soma a ele.',
    outOfPeriod: 'O honorário mensal combinado vale para meses que ficam fora da cobrança.',
    replaced: 'Outro honorário tomou o lugar do valor fixo, e ainda há parcelas dele em aberto.',
    neverPlanned: 'Outro honorário tomou o lugar do valor fixo, e parte dele nunca entrou em uma cobrança.',
    usedUp: 'O novo valor fixo já está coberto pelo que foi cobrado do anterior. Confira se ele era um honorário a mais.',
    abovePrice: (above: string) => `cobrado ${above} acima do combinado`,
    undone: 'Um mês ou parcela já faturado ainda tem uma diferença a cobrar.',
    openFees: 'Abrir honorários do processo',
    restricted: (count: number, amount: string) =>
        `Processo restrito · ${count === 1 ? '1 item' : `${count} itens`} · ${amount}. Quem tem acesso ao processo resolve o que falta.`,
};
