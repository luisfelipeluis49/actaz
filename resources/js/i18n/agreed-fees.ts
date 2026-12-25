/** Agreed fees in the billing queue, on a draft, and how a case bills them (#519, ADR 0099). */
export const agreedFeesText = {
    title: 'Honorários combinados',
    include: (description: string, label: string) => `Incluir ${description}, ${label}`,
    fee: 'Honorário',
    dueOn: 'Vencimento',
    noDueDate: '—',
    restricted: (count: number) =>
        `Processo restrito · ${count === 1 ? '1 honorário combinado' : `${count} honorários combinados`}`,
    coveredHours:
        'Este processo tem honorário mensal ou fixo, que pode já pagar estas horas. Marque só as que o cliente deve pagar à parte.',
    removeItem: (description: string) => `Remover ${description} do rascunho`,

    planTitle: 'Cobrança do honorário',
    planIntro:
        'Diga quando este honorário deve ser cobrado. Cada mês ou parcela entra uma única vez na fila de faturamento, e uma pessoa confere e emite a fatura.',
    noPlan: 'A cobrança ainda não foi definida, por isso nada deste honorário entra na fila.',
    different: (left: string) =>
        `As parcelas não somam o que falta cobrar (${left}). Nenhuma entra na fila até você corrigir.`,
    replaced:
        'Há parcelas que venceriam depois de outro honorário tomar o lugar do valor fixo, e por isso elas não entram na fila. Em “Alterar cobrança”, tire as que não são mais devidas. Para cobrar uma delas, acrescente um item manual à fatura.',
    outOfPeriod:
        'Há um honorário mensal em vigor depois do último mês desta cobrança. Para ele entrar na fila, mude o último mês e registre uma pausa nos meses em que nada deve ser cobrado, senão eles também entram.',
    undone: 'Uma fatura cobrou só o resto de um mês ou parcela, porque o restante tinha sido cobrado em um evento ou em uma prestação de contas. Essa cobrança foi cancelada depois. Registre um novo evento para essa diferença, ou cancele a fatura e faça outra.',
    otherKind: 'O acordo em vigor não é mensal nem fixo. Aqui aparece só o que ficou de um acordo anterior.',
    closedIn: (month: string) => `O processo foi encerrado em ${month}. Este é o último mês cobrado.`,

    previousFee: 'E o valor combinado antes?',
    previousFeeHint: 'Já há outro honorário combinado neste processo. A resposta decide o que ainda falta cobrar.',
    previousFeeRequired: 'Escolha uma opção',
    replaces: 'Substitui o valor anterior',
    adds: 'Soma ao anterior',
    unanswered: (version: number, value: string) =>
        `A versão ${version} do acordo (${value}) não diz se substitui o valor anterior ou se soma a ele. Enquanto ninguém responder, as parcelas não entram na fila.`,

    eventTarget: 'A que mês ou parcela este valor se refere?',
    eventTargetHint:
        'Este valor é abatido do mês ou da parcela na fila de faturamento. Se sobrar uma diferença, só ela continua na fila. Ele não pode passar do que falta.',
    eventTargetRequired: 'Escolha o mês ou a parcela',
    eventApart: 'Nenhum: é um valor à parte',
    eventTargetOption: (description: string, amount: string, due: string | null) =>
        due ? `${description} (${amount}, vence em ${due})` : `${description} (${amount})`,
    eventTargetIs: (target: string) => `Referente a: ${target}`,
    eventTargetMissing: 'Este evento não diz a que mês ou parcela se refere. A cobrança pode sair em dobro.',
    answerEvent: 'Informar mês ou parcela',
    changeEvent: 'Alterar mês ou parcela',
    saveEvent: 'Salvar resposta',
    monthly: (amount: string) => `${amount} por mês`,
    fixed: (amount: string) => `Valor combinado: ${amount}`,
    period: 'Período',
    periodFrom: (first: string, last: string | null) => (last ? `De ${first} a ${last}` : `Desde ${first}, sem fim`),
    pauses: 'Pausas',
    noPauses: 'Nenhuma',
    pause: (from: string, to: string | null) => (to ? `De ${from} a ${to}` : `Desde ${from}, sem data para voltar`),
    billedMonths: 'Meses já cobrados',
    noneBilled: 'Nenhum',
    instalments: 'Parcelas',
    instalment: 'Parcela',
    instalmentNumber: (number: number, total: number) => `${number} de ${total}`,
    amount: 'Valor',
    state: 'Situação',
    billed: 'Já cobrada',
    open: 'A faturar',
    openEarlier: 'A faturar, de um honorário anterior',
    openRest: (rest: string) => `Falta faturar ${rest}`,
    chargedOutside: 'Já cobrado sem parcela',

    define: 'Definir cobrança',
    change: 'Alterar cobrança',
    save: 'Salvar cobrança',
    failed: 'A cobrança não foi salva',
    firstMonth: 'Primeiro mês a cobrar',
    firstMonthHint: 'Os meses desde este entram na fila. Deixe de fora os que já foram cobrados.',
    lastMonth: 'Último mês (opcional)',
    lastMonthHint: 'Sem ele, a cobrança segue até alguém informar o fim.',
    addPause: 'Adicionar pausa',
    pauseFrom: 'Pausa desde',
    pauseTo: 'Até (opcional)',
    removePause: (position: number) => `Remover pausa ${position}`,
    noProration: 'Um mês é sempre cobrado inteiro, no valor que valia no primeiro dia dele.',
    chargedBefore: 'Já cobrado fora daqui',
    chargedBeforeHint:
        'Parte deste valor combinado que o escritório já cobrou do cliente sem usar estas parcelas. Conta só para o honorário fixo atual.',
    divide: 'Dividir em parcelas mensais',
    divideCount: 'Número de parcelas',
    divideFirst: 'Primeiro vencimento',
    divideAction: 'Dividir',
    instalmentDue: (position: number) => `Vencimento da parcela ${position}`,
    instalmentAmount: (position: number) => `Valor da parcela ${position}`,
    addInstalment: 'Adicionar parcela',
    removeInstalment: (position: number) => `Remover parcela ${position}`,
    earlier: 'Parcelas de um honorário anterior',
    earlierHint:
        'Elas não fazem parte da soma acima. As que venceram antes da troca continuam na fila até serem cobradas. Marque só as que o escritório não vai mais cobrar.',
    giveUp: (number: string, amount: string, due: string) =>
        `Não cobrar mais a parcela ${number}, de ${amount}, com vencimento em ${due}`,
    left: 'Falta cobrar',
    sum: 'Soma das parcelas',
};
