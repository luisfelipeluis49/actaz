/** Agreed fees in the billing queue, on a draft, and how a case bills them (#519, ADR 0099). */
const joined = (versions: number[]) =>
    new Intl.ListFormat('pt-BR', { type: 'conjunction' }).format(versions.map(String));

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
        'Há parcelas que venceriam depois de outro honorário tomar o lugar do valor fixo, e por isso elas não entram na fila. Em “Alterar cobrança”, marque as que não são mais devidas. Para cobrar uma delas, acrescente um item manual à fatura.',
    outOfPeriod:
        'Há um honorário mensal combinado para meses que ficam fora desta cobrança. Para eles entrarem na fila, mude o primeiro ou o último mês e registre uma pausa nos meses em que nada deve ser cobrado, senão eles também entram. Se eles não são devidos, salve a cobrança como está.',
    neverPlanned:
        'Um valor fixo foi substituído, e parte dele nunca entrou em uma cobrança. Em “Alterar cobrança”, marque o que o escritório não vai mais cobrar. Para cobrar essa parte, acrescente um item manual à fatura e depois marque-a.',
    undone: 'Um mês ou parcela já faturado ainda tem uma diferença a cobrar: outra cobrança foi cancelada depois da fatura, ou um valor maior foi combinado para esse mês. Registre um evento de honorários para a diferença, ou cancele a fatura e faça outra.',
    abovePrice: (above: string, client: string | null) =>
        `O que já foi cobrado passa em ${above} do valor fixo combinado${client ? ` com ${client}` : ''}. Nada mais dele entra na fila.`,
    usedUp: (client: string | null) =>
        `Não falta cobrar nada do novo valor fixo combinado${client ? ` com ${client}` : ''}, porque o que já foi cobrado do anterior conta para ele.`,
    furtherFee:
        'Se o novo valor é um honorário a mais, como o de um recurso, registre outra versão do acordo com o total dos dois valores e a resposta “Substitui o valor anterior”: a diferença entra na cobrança.',
    /** Of a client who left the case: another version would be agreed by the client of the case now. */
    furtherFeeOfOther:
        'Se o novo valor é um honorário a mais, como o de um recurso, acrescente um item manual a uma fatura desse cliente, porque uma nova versão do acordo valeria para o cliente atual do processo.',
    wrongCharge: 'Se alguma cobrança está errada, cancele ou corrija a fatura.',
    leaveAsIs: 'Se está tudo certo, abra “Alterar cobrança” e salve como está.',
    otherKind: 'O acordo em vigor não é mensal nem fixo. Aqui aparece só o que ficou de um acordo anterior.',
    closedIn: (month: string) => `O processo foi encerrado em ${month}. Este é o último mês cobrado.`,

    previousFee: 'E o valor combinado antes?',
    previousFeeHint:
        'Já há outro honorário combinado neste processo. “Substitui” encerra o anterior quando o novo começa a valer. “Soma” mantém os dois.',
    /** Fixed after fixed. `charged`: of the fee before, if any. */
    previousFixedHint: (charged: string | null) =>
        `“Substitui” corrige ou troca o valor fixo: o que já foi cobrado deste cliente pelo anterior conta como parte do novo${charged ? ` (já cobrado: ${charged})` : ''}. Para um honorário a mais, como o de um recurso, escolha “Soma ao anterior”.`,
    previousSeveralHint:
        'Há mais de um honorário combinado neste processo. “Substitui” encerra só os que você marcar, quando o novo começa a valer. “Soma” mantém todos.',
    previousFeeRequired: 'Escolha uma opção',
    replaces: 'Substitui o valor anterior',
    adds: 'Soma ao anterior',
    /** With more than one fee before. */
    replacesSome: 'Substitui um ou mais deles',
    addsToAll: 'Soma a todos eles',
    replacedFees: 'Quais honorários este substitui?',
    replacedFeesHint: 'Os que você não marcar continuam valendo junto com o novo.',
    replacedFixedHint: (charged: string) =>
        `Se marcar o valor fixo e o novo também for fixo, o que já foi cobrado dele (${charged}) conta como parte do novo.`,
    ofVersions: (versions: number[]) => `${versions.length > 1 ? 'versões' : 'versão'} ${joined(versions)}`,
    replacesVersions: (versions: number[]) =>
        versions.length > 1 ? `Substitui as versões ${joined(versions)}` : `Substitui a versão ${joined(versions)}`,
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
    fixed: (amount: string, client: string | null) => `Valor combinado${client ? ` com ${client}` : ''}: ${amount}`,
    period: 'Período',
    periodFrom: (first: string, last: string | null) => (last ? `De ${first} a ${last}` : `Desde ${first}, sem fim`),
    pauses: 'Pausas',
    noPauses: 'Nenhuma',
    pause: (from: string, to: string | null) => (to ? `De ${from} a ${to}` : `Desde ${from}, sem data para voltar`),
    billedMonths: 'Meses já cobrados',
    noneBilled: 'Nenhum',
    instalments: 'Parcelas',
    instalment: 'Parcela',
    /** The client only when it is not the client of the case. */
    instalmentNumber: ({ number, total, client }: { number: number; total: number; client: string | null }) =>
        `${number} de ${total}${client ? `, de ${client}` : ''}`,
    amount: 'Valor',
    state: 'Situação',
    billed: 'Já cobrada',
    open: 'A faturar',
    openEarlier: 'A faturar, de outro honorário',
    givenUp: 'Não será cobrada',
    openRest: (rest: string) => `Falta faturar ${rest}`,
    chargedOutside: 'Já cobrado sem parcela',
    givenUpTotal: 'Não será mais cobrado',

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
    earlier: 'Parcelas de outro honorário',
    earlierHint:
        'Elas não fazem parte da soma acima. As que venceram antes da troca continuam na fila até serem cobradas. Marque só as que o escritório não vai mais cobrar.',
    giveUp: (number: string, amount: string, due: string) =>
        `Não cobrar mais a parcela ${number}, de ${amount}, com vencimento em ${due}`,
    giveUpRest: (amount: string, client: string | null) =>
        `Não cobrar mais ${amount} de um valor fixo anterior${client ? `, de ${client}` : ''}, que ficaram sem parcela`,
    plansOther: (client: string) =>
        `Estas parcelas são do valor combinado com ${client}, que não é mais o cliente do processo.`,
    left: 'Falta cobrar',
    sum: 'Soma das parcelas',
};
