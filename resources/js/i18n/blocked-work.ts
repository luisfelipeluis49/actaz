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
    noPlan: 'Ninguém disse ainda quando cobrar este honorário.',
    differentPlan: 'As parcelas não somam o que falta cobrar deste honorário.',
    unanswered: 'O novo valor combinado não diz se substitui o anterior ou se soma a ele.',
    outOfPeriod: 'O honorário mensal em vigor começou depois do último mês da cobrança.',
    replaced: 'Outro honorário tomou o lugar do valor fixo, e ainda há parcelas dele em aberto.',
    undone: 'Uma fatura cobrou só o resto de um mês ou parcela, e a outra parte da cobrança foi cancelada depois.',
    openFees: 'Abrir honorários do processo',
    restricted: (count: number, amount: string) =>
        `Processo restrito · ${count === 1 ? '1 item' : `${count} itens`} · ${amount}. Quem tem acesso ao processo resolve o que falta.`,
};
