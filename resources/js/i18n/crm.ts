import consentText from '../../consent/2026-12-04.v1.json';

export const crm = {
    contacts: 'Clientes e leads',
    newLead: 'Novo lead',
    triage: 'Triagem inicial',
    back: 'Voltar para clientes e leads',
    search: 'Buscar por nome, e-mail ou telefone',
    filter: 'Filtrar',
    all: 'Todos',
    noContacts: 'Nenhum contato encontrado.',
    type: 'Tipo',
    status: 'Situação',
    source: 'Origem',
    name: 'Nome',
    email: 'E-mail',
    phone: 'Telefone',
    subject: 'Assunto',
    description: 'Descrição da solicitação',
    channel: 'Canal da autorização',
    selectChannel: 'Selecione um canal',
    phoneChannel: 'Telefone',
    inPerson: 'Presencial',
    save: 'Cadastrar lead',
    saving: 'Cadastrando…',
    privacyAcknowledgment: 'Li o aviso de privacidade.',
    privacyNotice: 'Ler o aviso de privacidade',
    opensInNewTab: '(abre em nova aba)',
    sensitiveNotice:
        'Evite incluir dados sensíveis desnecessários, como informações de saúde, biometria ou antecedentes criminais. Inclua esses dados somente se forem indispensáveis e você autorizar o tratamento.',
    staffSensitiveNotice:
        'Evite registrar dados sensíveis desnecessários, como informações de saúde, biometria ou antecedentes criminais. Leia ou apresente cada autorização à pessoa e registre somente as que ela conceder.',
    consents: 'Autorizações',
    noConsents: 'Nenhuma autorização registrada.',
    consentActive: 'Ativa',
    consentRevoked: 'Revogada',
    revoke: 'Revogar autorização',
    revokeConfirm: 'Registre a revogação somente após confirmar a identidade da pessoa e a finalidade solicitada.',
    revokeSensitiveConfirm:
        'O assunto, a descrição e os resumos das interações são mantidos quando o contato tem uma oportunidade ganha ou um processo vinculado. Nos demais casos, esses dados são apagados.',
};

export const triageText = {
    what: 'O lead entra no funil e na lista de entradas.',
    person: 'Quem procurou o escritório',
    request: 'O que a pessoa precisa',
    area: 'Área do assunto',
    unknownArea: 'Não sei / outro',
    sensitive:
        'Evite registrar dados sensíveis desnecessários, como informações de saúde, biometria ou antecedentes criminais.',
    readAloud: 'Leia ou apresente cada autorização à pessoa e registre somente as que ela conceder.',
    channel: 'Canal da autorização',
    cancel: 'Cancelar',
    known: {
        title: 'Este contato já existe?',
        saved: 'Nada foi salvo ainda, e o que você digitou continua aqui.',
        hidden: 'Você não tem acesso aos contatos. Peça a quem tem que confira antes de salvar.',
        email: 'mesmo e-mail',
        phone: 'mesmo telefone',
        document: 'mesmo CPF ou CNPJ',
        open: 'Abrir em nova aba',
        openLabel: (name: string) => `Abrir em nova aba: ${name}`,
        add: 'Adicionar assunto',
        addLabel: (name: string) => `Adicionar assunto a ${name}`,
        another: 'É outra pessoa: salvar novo lead',
    },
};

export const contactTypes: Record<string, string> = {
    lead: 'Lead',
    client: 'Cliente',
};
export const contactStatuses: Record<string, string> = {
    new: 'Novo',
    active: 'Ativo',
    inactive: 'Inativo',
    lost: 'Perdido',
    converted: 'Convertido',
};
export const contactSources: Record<string, string> = {
    manual: 'Cadastro manual',
    website_form: 'Formulário do site',
    website_chatbot: 'Assistente do site',
    whatsapp: 'WhatsApp',
    client_portal: 'Portal do cliente',
};

export const consentPurposeLabels = {
    service_sensitive_data: 'Dados sensíveis nesta solicitação',
    newsletter: 'Informações e novidades por e-mail',
};
export type ConsentPurpose = keyof typeof consentPurposeLabels;
export { consentText };

export const websiteIntakeOptions = {
    privacy_acknowledged: false,
    service_sensitive_data: false,
    newsletter: false,
    consent_text_version: consentText.version,
};

export const practiceAreas = {
    civel: 'Cível',
    trabalhista: 'Trabalhista',
    previdenciario: 'Previdenciário',
    criminal: 'Criminal',
    familia: 'Família',
    tributario: 'Tributário',
    empresarial: 'Empresarial',
    consumidor: 'Consumidor',
    outro: 'Outra',
};

export const lossReasons = {
    preco: 'Preço',
    concorrencia: 'Concorrência',
    fora_do_escopo: 'Fora do escopo',
    conflito_interesses: 'Conflito de interesses',
    sem_retorno: 'Sem retorno',
    desistencia: 'Desistência',
    outro: 'Outro',
};

const listOf = new Intl.ListFormat('pt-BR', { type: 'conjunction' });

export const funnelText = {
    title: 'Funil de atendimento',
    /** The line under the title: what is open and what waits for someone. */
    summary: (open: number, due: number, pending: number) =>
        `${listOf.format(
            [
                open === 0 ? 'Nenhuma oportunidade em andamento' : `${open} em andamento`,
                due > 0 && `${due} com follow-up pendente`,
                pending > 0 && `${pending} com itens de checklist a receber`,
            ].filter((part) => part !== false),
        )}.`,
    more: 'Mais',
    moreLabel: 'Mais opções do funil',
    opportunity: 'Oportunidade',
    opportunities: 'Oportunidades',
    noOpportunities: 'Nenhuma oportunidade.',
    newOpportunity: 'Nova oportunidade',
    editOpportunity: 'Editar oportunidade',
    createCase: 'Cadastrar processo',
    opportunityTitle: 'Título curto',
    titleHelp: 'Use um rótulo genérico, sem dados sensíveis ou detalhes do caso.',
    practiceArea: 'Área de atuação',
    responsible: 'Responsável',
    unassigned: 'Sem responsável',
    allMembers: 'Todos os responsáveis',
    allAreas: 'Todas as áreas',
    board: 'Quadro de oportunidades',
    filters: 'Filtrar oportunidades',
    search: 'Buscar oportunidade',
    searchHint: 'Título ou contato',
    results: (count: number) => (count === 1 ? '1 oportunidade' : `${count} oportunidades`),
    noCards: 'Nenhuma oportunidade nesta etapa.',
    cardActions: (title: string) => `Ações de ${title}`,
    moveToStage: (stage: string, asks: boolean) => `Mover para ${stage}${asks ? '…' : ''}`,
    moved: (title: string, stage: string) => `“${title}” foi movida para ${stage}.`,
    openContact: 'Abrir contato',
    openProposals: 'Ver propostas',
    created: 'Criação',
    age: (days: number) => (days === 0 ? 'Hoje' : days === 1 ? 'Há 1 dia' : `Há ${days} dias`),
    markLost: 'Registrar perda',
    lossReason: 'Motivo da perda',
    selectReason: 'Selecione um motivo',
    createOpportunity: 'Criar oportunidade',
    saveOpportunity: 'Salvar oportunidade',
    cancel: 'Cancelar',
    saved: 'Oportunidade salva.',
    stageSettings: 'Configurar etapas',
    stageSettingsHint: 'Cada alteração é salva na hora e vale para todo o escritório.',
    stageName: 'Nome da etapa',
    newStage: 'Nova etapa',
    addStage: 'Adicionar etapa',
    earlier: 'Mover etapa para antes',
    later: 'Mover etapa para depois',
    removeStage: 'Remover etapa',
    rename: 'Renomear',
    lawyerOnly: 'Só advogados',
    lawyerOnlyHint: 'Só advogados movem oportunidades para as etapas marcadas ou a partir delas.',
    outcome: { won: 'Ganho', lost: 'Perda' },
    unfoldStage: (stage: string) => `Abrir ${stage}`,
    foldStage: (stage: string) => `Recolher ${stage}`,
    recentOutcomes: (days: number, older: number) => {
        const shown = `Últimos ${days} dias.`;
        if (older === 0) return shown;
        return `${shown} ${older === 1 ? '1 mais antiga não aparece.' : `${older} mais antigas não aparecem.`}`;
    },
    stageSaved: 'Etapas atualizadas.',
    stage: 'Etapa',
    status: 'Situação',
    viewBoard: 'Abrir funil de atendimento',
    edit: 'Editar',
    lossReasonShown: (reason: string) => `Motivo da perda: ${reason}`,
};

export const opportunityStatuses = {
    open: 'Em andamento',
    won: 'Ganha',
    lost: 'Perdida',
};

/** Follow-ups (#36, ADR 0024): internal reminders to contact a lead; nothing is sent to the lead. */
export const followUpText = {
    title: 'Follow-ups pendentes',
    section: 'Follow-ups',
    intro: 'Lembretes internos: nada é enviado ao lead.',
    guidance:
        'Use linguagem informativa, sem insistência, e ofereça uma forma clara de a pessoa pedir para não ser mais procurada. Se ela responder, registre a resposta como interação de entrada; se desistir, marque a oportunidade como perdida (desistência). Os dois cancelam os follow-ups restantes.',
    openSummary: (open: number, late: number, today: number) => {
        if (open === 0) return 'Nenhum em aberto.';
        const parts = [
            late > 0 && `${late} ${late === 1 ? 'atrasado' : 'atrasados'}`,
            today > 0 && `${today} para hoje`,
        ];
        const details = listOf.format(parts.filter((part) => part !== false));
        return `${open} em aberto${details ? `: ${details}` : ''}.`;
    },
    endedSummary: (count: number) => (count === 1 ? '1 nesta lista.' : `${count} nesta lista.`),
    openList: 'Em aberto',
    doneList: 'Concluídos',
    cancelledList: 'Cancelados',
    late: 'Atrasados',
    today: 'Hoje',
    nextDays: 'Próximos dias',
    ended: 'Encerrados',
    sequence: (n: number) => `${n}º de 3`,
    noneTitle: 'Nenhum follow-up nesta lista',
    noneHint: 'Os lembretes para retomar o contato com quem ainda não respondeu aparecem aqui.',
    noneForUser: 'Nenhum follow-up para você nesta lista.',
    noneOpen: 'Nenhum follow-up em aberto.',
    done: 'Concluir',
    doneAndLog: 'Concluir e registrar interação',
    cancel: 'Cancelar follow-up',
    cancelTitle: 'Cancelar este follow-up?',
    cancelHint: 'Ele não volta a aparecer.',
    keep: 'Manter',
    moreActions: 'Mais ações',
    cancelledFor: (reason: string) => `Cancelado: ${reason}`,
    doneBy: (name: string, date: string) => `Concluído por ${name} em ${date}`,
    showEnded: (count: number) => (count === 1 ? 'Ver 1 encerrado' : `Ver ${count} encerrados`),
    hideEnded: 'Ocultar encerrados',
    viewOnly: 'Somente o advogado responsável ou um administrador pode concluir ou cancelar.',
    filters: 'Filtrar follow-ups',
    statusFilter: 'Situação',
    responsibleFilter: 'Responsável',
    dueBadge: 'Follow-up pendente',
    nextLabel: 'Próximo follow-up',
    completedNotice: (label: string) => `Follow-up concluído (${label}).`,
    cancelledNotice: (label: string) => `Follow-up cancelado (${label}).`,
    everyone: 'Todos',
    administrators: 'Com os administradores',
    noResponsible: 'Sem responsável',
};

export const followUpStatuses = {
    pending: 'Agendado',
    due: 'Pendente',
    done: 'Concluído',
    cancelled: 'Cancelado',
};

export const followUpCancelReasons = {
    replied: 'o lead respondeu',
    lost: 'oportunidade perdida',
    won: 'oportunidade ganha',
    manual: 'cancelado manualmente',
    merged: 'contato mesclado',
};

export const followUpResponsibleFilters = {
    mine_or_unassigned: 'Meus e sem responsável',
    mine: 'Meus',
    unassigned: 'Sem responsável',
};

export const conflictText = {
    details: 'Partes contrárias e conflitos',
    loading: 'Carregando partes contrárias…',
    emptyParties: 'Nenhuma parte contrária cadastrada.',
    name: 'Nome da parte contrária',
    document: 'CPF ou CNPJ (opcional)',
    documentSaved: 'Documento registrado',
    add: 'Adicionar parte',
    addParty: 'Adicionar parte contrária',
    remove: (name: string) => `Remover ${name}`,
    check: 'Verificar conflitos',
    possible: 'Possível conflito de interesses',
    noHits: 'Nenhum possível conflito encontrado.',
    noHitsCompared: 'Nenhum possível conflito no que foi comparado.',
    releasedCompared: 'Os possíveis conflitos encontrados foram liberados.',
    cleared: 'Liberado com justificativa',
    match: {
        document: 'CPF ou CNPJ igual',
        exact_name: 'Nome igual',
        similar_name: 'Nome semelhante',
    },
    /** Where the name was found. A link to the case, the contact or the record follows. */
    source: {
        client: 'Cliente atual ou anterior',
        lead: 'Lead de outra oportunidade',
        lead_opponent: 'Parte contrária no atendimento de',
        former_lead_record: 'Ex-lead',
        former_client_record: 'Ex-cliente',
        case_opponent: 'Parte contrária no processo',
        case_client: 'Cliente no processo',
    },
    openContact: 'Abrir contato',
    openCase: 'Abrir processo',
    record: (id: number) => `Registro de conflito nº ${id}`,
    conflictRecord: 'Registro de conflito',
    restricted: {
        restricted_case:
            'Existe um processo que você não pode ver. Peça a um administrador do escritório que faça a verificação.',
        restricted_crm:
            'Existe um registro do atendimento que você não pode ver. Peça a um administrador do escritório que faça a verificação.',
        withheld_case: 'Use “Verificar conflitos” para ver o processo e decidir.',
    },
    unreadableRecord: 'Um registro do escritório não pôde ser lido e ficou fora da comparação. Avise o suporte.',
    unnamedParty:
        'O texto de uma parte contrária não traz um nome que possa ser comparado. Essa parte ficou fora da verificação.',
    noSimilarity: 'A busca por nomes semelhantes está indisponível. A verificação compara nomes exatos e documentos.',
    release: 'Liberar conflitos',
    justification: 'Justificativa da liberação',
    justificationHelp: 'Use pelo menos 20 caracteres. A justificativa será registrada no histórico de auditoria.',
    saveClearance: 'Registrar liberação',
    cancel: 'Cancelar',
    failed: 'Não foi possível concluir a operação. Tente novamente.',
    reopenParties: 'Reabra a oportunidade antes de alterar as partes contrárias.',
    resultChanged: 'Os resultados mudaram. Verifique os conflitos novamente antes de liberar.',
    forbidden: 'Seu perfil não permite esta operação.',
    /** What the check is about changes what the reader does next. */
    opportunity: {
        side: { contact: 'ao do contato', opposing_party: 'ao da parte contrária' },
        review: 'Revise as possíveis correspondências antes de marcar a oportunidade como ganha.',
        ask: 'Peça a um administrador ou ao advogado responsável que revise as correspondências antes de marcar a oportunidade como ganha.',
        unreadable: 'Até a correção, a oportunidade não pode ser marcada como ganha.',
        released: 'Liberação registrada. A oportunidade pode ser movida para Ganho.',
    },
    legalCase: {
        side: { contact: 'ao do cliente', opposing_party: 'ao da parte contrária' },
        review: 'O processo está salvo. Revise as correspondências e, se não houver conflito, libere com uma justificativa.',
        ask: 'O processo está salvo. Peça a um administrador ou ao advogado responsável que revise as correspondências.',
        released: 'Possíveis conflitos liberados com justificativa.',
    },
} as const;

export const checklistStatuses = {
    pendente: 'Pendente',
    recebido: 'Recebido',
    dispensado: 'Dispensado',
} as const;

export const checklistKinds = {
    documento: 'Documento',
    tarefa: 'Tarefa',
} as const;

export const checklistText = {
    templates: 'Modelos de checklist',
    checklists: 'Checklists de entrada',
    noChecklists: 'Nenhum checklist aplicado.',
    noTemplates: 'Nenhum modelo disponível.',
    apply: 'Aplicar modelo',
    applied: 'Checklist aplicado.',
    progress: (received: number, total: number) => `${received} de ${total} recebidos`,
    waived: (count: number) => `${count} ${count === 1 ? 'dispensado' : 'dispensados'}`,
    requiredPending: (count: number) =>
        count === 1 ? '1 item obrigatório pendente' : `${count} itens obrigatórios pendentes`,
    pendingBadge: (count: number) => (count === 1 ? '1 pendência' : `${count} pendências`),
    open: 'Abrir checklist',
    winWarning: 'Oportunidade ganha com itens obrigatórios pendentes',
    required: 'Obrigatório',
    optional: 'Opcional',
    status: 'Status',
    updateStatus: 'Atualizar status',
    receive: 'Marcar recebido',
    backToPending: 'Voltar para pendente',
    waive: 'Dispensar',
    waiveItem: 'Dispensar item',
    waivedFor: (reason: string) => `Dispensado: ${reason}`,
    cancel: 'Cancelar',
    reason: 'Motivo da dispensa',
    reasonHelp: 'Descreva o motivo em até 160 caracteres. Não inclua dados pessoais.',
    updatedBy: (name: string) => `Último registro por ${name}`,
    newTemplate: 'Novo modelo',
    templateName: 'Nome do modelo',
    anyArea: 'Todas as áreas',
    templateHelp: 'Use nomes e itens genéricos. As alterações valem para as próximas aplicações do modelo.',
    item: (position: number) => `Item ${position}`,
    itemLabel: 'Nome do item',
    kind: 'Tipo',
    addItem: 'Adicionar item',
    removeItem: 'Remover item',
    moveUp: 'Mover item para cima',
    moveDown: 'Mover item para baixo',
    save: 'Salvar',
    templateSaved: 'Modelo salvo.',
} as const;

export const leadDistribution = {
    subjectArea: 'Área do assunto',
    unknownArea: 'Não sei / outro',
    heading: 'Distribuição de novos leads',
    enabled: 'Ativar distribuição automática',
    description:
        'Novos leads são encaminhados a advogados ativos conforme a área do assunto e a quantidade de oportunidades abertas.',
    memberAreas: (name: string) => `Áreas de atuação de ${name}`,
    saveSetting: 'Salvar configuração',
    saveAreas: 'Salvar áreas de atuação',
};

export const retentionText = {
    records: 'Registros de conflito',
    empty: 'Nenhum registro de conflito.',
    kind: 'Tipo',
    formerLead: 'Ex-lead',
    formerClient: 'Ex-cliente',
    name: 'Nome',
    opponents: 'Partes contrárias',
    triagedOn: 'Triagem',
    erasedOn: 'Eliminação',
    erase: 'Eliminar dados (LGPD)',
    confirm: 'Confirmar eliminação',
    cancel: 'Cancelar',
    deleted:
        'A eliminação remove o contato, seus dados pessoais, interações, consentimentos, acompanhamentos, checklists e propostas.',
    retained:
        'Se houver parte contrária registrada ou proposta emitida, um registro mínimo de conflito poderá ser mantido por cinco anos, sem uso comercial.',
    lost_lead: 'Eliminação após perda',
    no_reply: 'Eliminação por falta de retorno',
    client_closed: 'Anonimização após encerramento',
    anonymized: 'Dados pessoais anonimizados',
};

export const chatbotOptionalPhone = 'Telefone (opcional)';

export const supervisionText = {
    notice: (name: string) =>
        `A consultoria jurídica e a contratação de serviços advocatícios são privativas de advogados. Você atua sob a supervisão de ${name}.`,
    assistant: 'Assistente',
    noAssistant: 'Sem assistente',
    supervisor: 'Advogado supervisor',
    noSupervisor: 'Sem supervisor',
    kind: 'Tipo de supervisão',
    kinds: { estagiario: 'Estagiário', advogado_supervisionado: 'Advogado supervisionado' },
    save: 'Salvar',
    editTriage: 'Editar triagem',
} as const;

export const reportText = {
    title: 'Relatórios de conversão',
    intro: 'Conversão por mês de criação da oportunidade, com oportunidades ainda ativas e registros históricos anonimizados. Não há dados de contato neste relatório.',
    adminOnly: 'Visível somente para administradores.',
    filters: 'Filtros',
    from: 'Mês inicial',
    to: 'Mês final',
    area: 'Área de atuação',
    channel: 'Origem',
    all: 'Todas',
    apply: 'Aplicar filtros',
    defaults: 'Sem filtros de período, o relatório mostra os últimos 12 meses.',
    totals: 'Totais',
    created: 'Criadas',
    won: 'Ganhas',
    lost: 'Perdidas',
    open: 'Em aberto',
    conversion: 'Taxa de conversão',
    noOutcome: 'Sem desfecho',
    empty: 'Nenhuma oportunidade no período selecionado.',
    byMonth: 'Oportunidades por mês de criação',
    byArea: 'Conversão por área de atuação',
    byLossReason: 'Motivos de perda',
    byLawyer: 'Conversão por responsável',
    byChannel: 'Conversão por origem',
    month: 'Mês',
    areaColumn: 'Área',
    reason: 'Motivo',
    count: 'Quantidade',
    lawyer: 'Responsável',
    unassigned: 'Sem responsável',
    removedMember: 'Membro removido',
    noSource: 'Sem origem',
} as const;
