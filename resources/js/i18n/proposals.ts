/** Copy of the proposals (#395): the list, the draft, the issued document, templates and fee table. */

const counted = (count: number, one: string, many: string) => `${count} ${count === 1 ? one : many}`;

/** Labels of the document itself, on screen and on paper. */
export const proposalText = {
    title: 'Propostas',
    proposal: 'Proposta',
    version: 'Versão',
    client: 'Cliente',
    firm: 'Escritório',
    lawyer: 'Advogado responsável',
    status: 'Situação',
    sentOn: 'Data de envio',
    validUntil: 'Válida até',
    acceptedOn: 'Data do aceite',
    rejectedOn: 'Data da recusa',
    object: 'Objeto',
    scope: 'Alcance do patrocínio',
    allInstances: 'Todos os atos e instâncias',
    specificInstance: 'Limitado a uma instância',
    mode: 'Modalidade de honorários',
    fixedAmount: 'Honorários fixos (R$)',
    hourlyRate: 'Valor por hora (R$)',
    monthlyRate: 'Mensalidade (R$)',
    hours: 'Horas estimadas',
    months: 'Meses estimados',
    claimAmount: 'Valor da causa (R$)',
    percentage: 'Percentual (%)',
    successPercentage: 'Percentual de êxito (%)',
    successMoney: 'Honorários de êxito pagos em dinheiro',
    estimated: 'Honorários contratuais estimados',
    payment: 'Condições de pagamento',
    expenses: 'Despesas incluídas',
    courtCosts: 'Custas judiciais incluídas',
    settlement: 'Honorários em caso de acordo',
    sucumbencia: 'Cláusula de sucumbência',
    adjustment: 'Reajuste e rescisão',
    yes: 'Sim',
    no: 'Não',
    contract: 'Gere e assine o contrato de honorários antes de iniciar o trabalho.',
    printView: 'Versão para impressão',
    print: 'Imprimir proposta',
} as const;

export const feeModes = {
    fixo: 'Fixo',
    percentual_sobre_valor_causa: 'Percentual sobre o valor da causa',
    exito: 'Êxito',
    por_hora: 'Por hora',
    mensal_partido: 'Mensal (partido)',
    hibrido: 'Híbrido (fixo + êxito)',
} as const;

export const proposalStatuses = {
    draft: 'Rascunho',
    sent: 'Enviada',
    accepted: 'Aceita',
    rejected: 'Recusada',
    expired: 'Expirada',
} as const;

/** The proposals of an opportunity and the dialog that starts one. */
export const proposalListText = {
    summary: (total: number, drafts: number, waiting: number) => {
        if (total === 0) return 'nenhuma proposta ainda.';
        const parts = [
            counted(total, 'proposta', 'propostas'),
            drafts > 0 && `${drafts} em rascunho`,
            waiting > 0 && `${waiting} aguardando resposta`,
        ];
        return `${parts.filter(Boolean).join(', ')}.`;
    },
    numbered: (id: number) => `Proposta ${id}`,
    version: (version: number) => `Versão ${version}`,
    validUntil: (date: string) => `válida até ${date}`,
    expiredOn: (date: string) => `venceu em ${date}`,
    earlier: 'Versões anteriores:',
    none: 'Nenhuma proposta ainda',
    noneHint: 'Crie a primeira para registrar honorários, condições e validade.',
    noneIssued: 'As propostas enviadas ao cliente aparecem aqui.',
    settings: 'Mais',
    templates: 'Modelos de proposta',
    feeTable: 'Tabela seccional',
    start: 'Nova proposta',
    startHint: 'Parta de um modelo ou em branco. Os honorários podem ser calculados agora ou no rascunho.',
    model: 'Modelo',
    noModel: 'Em branco',
    modeLater: 'Definir no rascunho',
    modeFromModel: 'Usar os do modelo',
    create: 'Criar rascunho',
    cancel: 'Cancelar',
} as const;

/** The fields of a proposal's terms, in the draft and in a template. */
export const termsText = {
    objectTitle: 'Objeto e alcance',
    objectHint: 'Inclua apenas as informações necessárias para a proposta.',
    scope: 'Alcance do patrocínio',
    allInstances: 'Todos os atos e instâncias',
    specificInstance: 'Uma instância',
    instance: 'Instância abrangida',
    validity: 'Validade',
    validityUnit: 'dias corridos',
    feesTitle: 'Honorários',
    mode: 'Modalidade',
    choose: 'Selecione',
    fixed: 'Honorários fixos',
    hourly: 'Valor por hora',
    monthly: 'Mensalidade',
    hours: 'Horas estimadas',
    months: 'Meses estimados',
    claim: 'Valor da causa',
    percentage: 'Percentual',
    successPercentage: 'Percentual de êxito',
    benefit: 'Benefício econômico estimado',
    sucumbenciaEstimate: 'Sucumbência estimada',
    sucumbenciaHint: 'Informe mesmo que seja zero.',
    successMoney: 'Honorários de êxito pagos em dinheiro',
    noEconomicContent: 'Matéria de família sem conteúdo econômico',
    proBono: 'Atuação pro bono',
    serviceUf: 'UF da prestação do serviço',
    firmUf: (uf: string | null) => (uf ? `UF do escritório (${uf})` : 'UF do escritório'),
    service: 'Referência na tabela seccional',
    noService: 'Sem referência',
    noneForUf: (uf: string | null) =>
        uf ? `Nenhum serviço cadastrado para ${uf}.` : 'Escolha a UF para ver os serviços.',
    unavailable: 'Serviço indisponível: escolha outro',
    paymentTitle: 'Pagamento e despesas',
    clausesTitle: 'Outras cláusulas',
    inReais: ' em reais',
    inPercent: ' em porcentagem',
    badAmount: 'Digite um valor como 1.500,00.',
    badPercentage: 'Digite um percentual de até 100, como 20 ou 12,5.',
} as const;

/** What the fee rules say about the terms. */
export const reviewText = {
    success: 'Êxito estimado',
    combined: 'Com a sucumbência estimada',
    minimum: 'Mínimo seccional',
    result: 'Resultado do cálculo',
    calculating: 'Calculando honorários…',
    failed: 'Não foi possível atualizar o cálculo.',
    clear: 'Nada impede estes honorários.',
    toSolve: (count: number) => counted(count, 'item a resolver', 'itens a resolver'),
    toConfirm: (count: number) => counted(count, 'aviso para confirmar', 'avisos para confirmar'),
    warnings: (count: number) => counted(count, 'aviso', 'avisos'),
    confirm: 'Confirmo a análise deste aviso',
    confirmed: 'Análise confirmada',
    goTo: 'Ir para o campo',
} as const;

export const draftText = {
    draftOf: (version: number) => `Rascunho da versão ${version} para `,
    saved: 'Rascunho salvo',
    unsaved: 'Alterações não salvas',
    save: 'Salvar rascunho',
    review: 'Revisão para envio',
    missingOab: 'Inscrição ativa na OAB pendente',
    send: 'Registrar envio',
    sendingNote: 'Registra a data e a versão emitida. Entregue a proposta ao cliente pelo canal combinado.',
    unsavedFirst: 'Salve o rascunho para poder enviar.',
    blocked: 'Resolva os itens para poder enviar.',
    unconfirmed: 'Confirme os avisos para poder enviar.',
    ready: 'Tudo pronto para o envio.',
} as const;

const ISSUED = {
    sent: (sent: string, valid: string) => `enviada em ${sent}, válida até ${valid}`,
    accepted: (sent: string, _valid: string, resolved: string) => `enviada em ${sent}, aceita em ${resolved}`,
    rejected: (sent: string, _valid: string, resolved: string) => `enviada em ${sent}, recusada em ${resolved}`,
    expired: (sent: string, valid: string) => `enviada em ${sent}, venceu em ${valid} sem resposta`,
} as const;

export const issuedText = {
    story: (version: number, status: keyof typeof ISSUED, dates: { sent: string; valid: string; resolved: string }) =>
        `Versão ${version}, ${ISSUED[status](dates.sent, dates.valid, dates.resolved)}. Para `,
    more: 'Mais',
    parties: 'Partes',
    conditions: 'Condições',
    progress: 'Andamento',
    steps: {
        issued: 'Enviada ao cliente',
        sent: 'Aguardando resposta',
        accepted: 'Aceita pelo cliente',
        rejected: 'Recusada pelo cliente',
        expired: 'Venceu sem resposta',
    },
    until: (date: string) => `Válida até ${date}`,
    analysis: 'Análise no envio',
    analysisHint: 'Os números e os avisos como estavam quando a proposta foi enviada.',
    accept: 'Registrar aceite',
    acceptTitle: (id: number) => `Registrar o aceite da proposta ${id}?`,
    acceptNote: 'O aceite fica registrado com a data de hoje. Depois dele, gere e assine o contrato de honorários.',
    reject: 'Registrar recusa',
    rejectTitle: (id: number) => `Registrar a recusa da proposta ${id}?`,
    rejectNote: 'A recusa fica registrada com a data de hoje. Para negociar de novo, crie uma revisão.',
    revise: 'Criar revisão em rascunho',
} as const;

export const templateText = {
    title: 'Modelos de proposta',
    summary: (total: number) =>
        total === 0
            ? 'Um modelo já traz honorários e cláusulas para começar uma proposta.'
            : `${counted(total, 'modelo', 'modelos')}. Cada um já traz honorários e cláusulas para começar uma proposta.`,
    list: 'Modelos cadastrados',
    none: 'Nenhum modelo ainda',
    noneHint: 'Guarde o que se repete nas propostas de uma área: modalidade, percentuais e cláusulas.',
    add: 'Novo modelo',
    unnamed: 'Novo modelo',
    name: 'Nome do modelo',
    area: 'Área de atuação',
    allAreas: 'Todas as áreas',
    noMode: 'Modalidade a definir',
    create: 'Criar modelo',
    save: 'Salvar modelo',
    remove: 'Remover',
    removeTitle: (name: string) => `Remover o modelo “${name}”?`,
    removeNote: 'As propostas já criadas com ele não mudam.',
    editing: (name: string) => `Modelo ${name}`,
} as const;

export const minimumText = {
    title: 'Tabela seccional',
    summary: (total: number) =>
        total === 0
            ? 'Os valores mínimos da OAB que as propostas citam como referência.'
            : `${counted(total, 'serviço', 'serviços')} com o valor mínimo que as propostas citam como referência.`,
    caption: 'Serviços cadastrados',
    none: 'Nenhum serviço ainda',
    noneHint:
        'Cadastre os serviços da tabela da OAB que o escritório usa. A proposta avisa quando fica abaixo do mínimo.',
    noMatch: 'Nenhum serviço com esses filtros',
    noMatchHint: 'Tente outra busca ou limpe os filtros.',
    filters: 'Filtrar serviços',
    search: 'Buscar serviço',
    results: (count: number) => counted(count, 'serviço', 'serviços'),
    uf: 'UF',
    allUfs: 'Todas',
    area: 'Área de atuação',
    allAreas: 'Todas as áreas',
    anyArea: 'Todas',
    service: 'Serviço',
    minimum: 'Valor mínimo',
    actions: (service: string) => `Ações de ${service}`,
    actionsColumn: 'Ações',
    add: 'Novo serviço',
    edit: 'Editar',
    editTitle: 'Editar serviço',
    remove: 'Remover',
    removeTitle: (service: string) => `Remover “${service}” da tabela?`,
    removeNote: 'Rascunhos que citam este serviço vão pedir outra referência. Propostas enviadas não mudam.',
    create: 'Criar serviço',
    save: 'Salvar serviço',
    cancel: 'Cancelar',
    choose: 'Selecione',
    firmUf: (uf: string | null) => (uf ? `UF do escritório: ${uf}` : 'Definir UF do escritório'),
    firmUfTitle: 'UF do escritório',
    firmUfHint: 'Vale para as propostas que não indicam outra UF.',
    saveUf: 'Salvar UF',
} as const;
