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

export const interactionKinds = {
    ligacao: 'Ligação',
    email: 'E-mail',
    reuniao: 'Reunião',
    whatsapp: 'WhatsApp',
    nota: 'Nota',
    agendamento: 'Agendamento',
    documentos: 'Documentos',
};

export const interactionDirections = {
    entrada: 'Entrada',
    saida: 'Saída',
    interna: 'Interna',
};

export const interactionText = {
    timeline: 'Histórico de interações',
    empty: 'Nenhuma interação nesta página.',
    add: 'Registrar interação',
    correct: 'Corrigir',
    correction: 'Correção',
    corrected: 'Corrigido',
    saveCorrection: 'Registrar correção',
    cancelCorrection: 'Cancelar correção',
    correctionHelp: 'A correção gera um novo registro. O original permanece no histórico.',
    when: 'Data e hora da interação (horário de Brasília)',
    direction: 'Direção',
    summary: 'Resumo',
    required: 'Preencha os campos obrigatórios.',
    privacy: 'Registre somente o necessário. Omita dados sensíveis e detalhes de processos em segredo de justiça.',
    administrative: 'Registre apenas agendamentos, coleta de documentos ou contatos de saída para marcar um horário.',
    scheduling: 'Contato de saída para agendamento (opcional)',
    selectKind: 'Selecione um tipo',
    selectDirection: 'Selecione a direção',
    restricted: 'Registro restrito',
    cleared: 'Resumo removido após revogação da autorização.',
    saved: 'Interação registrada.',
    correctionSaved: 'Correção registrada.',
    pagination: 'Páginas do histórico de interações',
    previous: 'Interações mais recentes',
    next: 'Interações mais antigas',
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

export const funnelText = {
    title: 'Funil de atendimento',
    opportunity: 'Oportunidade',
    opportunities: 'Oportunidades',
    noOpportunities: 'Nenhuma oportunidade.',
    newOpportunity: 'Nova oportunidade',
    editOpportunity: 'Editar oportunidade',
    opportunityTitle: 'Título curto',
    titleHelp: 'Use um rótulo genérico, sem dados sensíveis ou detalhes do caso.',
    practiceArea: 'Área de atuação',
    responsible: 'Responsável',
    unassigned: 'Sem responsável',
    allMembers: 'Todos os responsáveis',
    allAreas: 'Todas as áreas',
    board: 'Quadro de oportunidades',
    filters: 'Filtrar oportunidades',
    noCards: 'Nenhuma oportunidade nesta etapa.',
    moveTo: 'Mover para…',
    move: 'Mover',
    moving: 'Movendo…',
    moved: (title: string, stage: string) => `“${title}” foi movida para ${stage}.`,
    drag: 'Arrastar oportunidade',
    age: (days: number) => (days === 0 ? 'Criada hoje' : days === 1 ? 'Há 1 dia' : `Há ${days} dias`),
    markLost: 'Registrar perda',
    lossReason: 'Motivo da perda',
    selectReason: 'Selecione um motivo',
    save: 'Salvar',
    cancel: 'Cancelar',
    saved: 'Oportunidade salva.',
    stageSettings: 'Configurar etapas',
    stageName: 'Nome da etapa',
    newStage: 'Nova etapa',
    addStage: 'Adicionar etapa',
    earlier: 'Mover etapa para antes',
    later: 'Mover etapa para depois',
    removeStage: 'Remover etapa',
    rename: 'Renomear',
    lawyerOnly: 'Somente advogados podem mover oportunidades para esta etapa ou a partir dela.',
    recentOutcomes: (days: number) => `Exibe os últimos ${days} dias.`,
    olderOutcomes: (count: number) =>
        count === 1 ? '1 oportunidade mais antiga não exibida.' : `${count} oportunidades mais antigas não exibidas.`,
    stageSaved: 'Etapas atualizadas.',
    noLinkedOpportunity: 'Sem vínculo',
    interactionOpportunity: 'Oportunidade (opcional)',
    interactionOpportunityRequired: 'Oportunidade em que você atua',
    linkedOpportunity: 'Oportunidade',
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
    intro: 'Lembretes internos para retomar o contato com leads que pediram atendimento e ainda não responderam. Nada é enviado automaticamente ao lead.',
    guidance:
        'Ao entrar em contato, use linguagem informativa, sem insistência, e ofereça uma forma clara de o lead pedir para não ser mais procurado. Se ele responder, registre a resposta como interação de entrada; se desistir, marque a oportunidade como perdida (desistência). Os dois cancelam todos os follow-ups restantes de uma vez.',
    sequence: (n: number) => `${n}º de 3`,
    dueOn: 'Data',
    contact: 'Contato',
    opportunity: 'Oportunidade',
    responsible: 'Responsável',
    status: 'Situação',
    actions: 'Ações',
    none: 'Nenhum follow-up.',
    noneForUser: 'Nenhum follow-up para você nesta lista.',
    done: 'Concluir',
    doneAndLog: 'Concluir e registrar interação',
    cancel: 'Cancelar follow-up',
    cancelConfirm: 'Cancelar este follow-up? Ele não volta a aparecer.',
    doneBy: (name: string, date: string) => `Concluído por ${name} em ${date}`,
    viewOnly: 'Somente o advogado responsável ou um administrador pode concluir ou cancelar.',
    filters: 'Filtrar follow-ups',
    filter: 'Filtrar',
    statusFilter: 'Situação',
    responsibleFilter: 'Responsável',
    next: (date: string) => `Follow-up: ${date}`,
    dueBadge: 'Follow-up pendente',
    results: 'Resultados',
    completedNotice: (label: string) => `Follow-up concluído (${label}).`,
    cancelledNotice: (label: string) => `Follow-up cancelado (${label}).`,
    openPage: 'Ver todos os follow-ups pendentes',
    administrators: 'Administradores (sem responsável)',
};

export const followUpStatuses = {
    pending: 'Agendado',
    due: 'Pendente',
    done: 'Concluído',
    cancelled: 'Cancelado',
};

export const followUpStatusFilters = {
    open: 'Agendados e pendentes',
    due: 'Pendentes',
    pending: 'Agendados',
    done: 'Concluídos',
    cancelled: 'Cancelados',
};

export const followUpCancelReasons = {
    replied: 'o lead respondeu',
    lost: 'oportunidade perdida',
    won: 'oportunidade ganha',
    manual: 'cancelado manualmente',
    merged: 'contato mesclado',
};

export const followUpResponsibleFilters = {
    all: 'Todos',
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
    remove: (name: string) => `Remover ${name}`,
    check: 'Verificar conflitos',
    review: 'Revise as possíveis correspondências antes de marcar a oportunidade como ganha.',
    possible: 'Possível conflito de interesses',
    noHits: 'Nenhum possível conflito encontrado.',
    cleared: 'Liberado com justificativa',
    clearedStatus: 'Liberação registrada. A oportunidade pode ser movida para Ganho.',
    exact_name: 'Nome igual',
    similar_name: 'Nome semelhante',
    documentMatch: 'CPF ou CNPJ igual',
    client: 'Cliente atual ou anterior',
    lead: 'Lead de outra oportunidade',
    lead_opponent: 'Parte contrária de outra oportunidade',
    former_lead_record: 'Ex-lead (registro de conflito)',
    former_client_record: 'Ex-cliente (registro de conflito)',
    case_opponent: 'Parte contrária em processo',
    case_client: 'Cliente vinculado a processo',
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
    selectTemplate: 'Selecione um modelo',
    apply: 'Aplicar modelo',
    applied: 'Checklist aplicado.',
    progress: (received: number, total: number) => `${received} de ${total} recebidos`,
    waived: (count: number) => `${count} ${count === 1 ? 'dispensado' : 'dispensados'}`,
    requiredPending: (count: number) =>
        count === 1 ? '1 item obrigatório pendente' : `${count} itens obrigatórios pendentes`,
    winWarning: 'Oportunidade ganha com itens obrigatórios pendentes',
    required: 'Obrigatório',
    optional: 'Opcional',
    status: 'Status',
    updateStatus: 'Atualizar status',
    reason: 'Motivo da dispensa',
    reasonHelp: 'Descreva o motivo em até 160 caracteres. Não inclua dados pessoais.',
    updatedBy: (name: string) => `Último registro por ${name}`,
    statusSaved: 'Status salvo.',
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

export const contactMergeText = {
    open: 'Mesclar com outro contato',
    searchLabel: 'Nome, e-mail ou telefone do contato de destino',
    search: 'Buscar',
    searching: 'Buscando…',
    empty: 'Nenhum contato encontrado.',
    failed: 'Não foi possível buscar os contatos. Tente novamente.',
    choose: 'Selecione o contato de destino',
    confirm: 'Confirmar mesclagem',
    notice: 'O contato atual será removido. Todos os registros vinculados serão transferidos para o contato selecionado.',
    cancel: 'Cancelar',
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
