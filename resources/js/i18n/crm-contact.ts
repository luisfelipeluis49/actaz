/** Copy of the contacts (#395): their list, and a contact's page with its history and dialogs. */

/** "1 lead", "12 leads". */
const counted = (count: number, one: string, many: string) => `${count} ${count === 1 ? one : many}`;

export const contactListText = {
    total: (count: number, type: string | null) => {
        if (type === 'client') return counted(count, 'cliente', 'clientes');
        if (type === 'lead') return counted(count, 'lead', 'leads');
        return counted(count, 'contato', 'contatos');
    },
    found: (count: string) => `${count} com esses filtros.`,
    filters: 'Filtrar contatos',
    search: 'Buscar contato',
    searchHint: 'Nome, e-mail ou telefone',
    lists: 'Tipo de contato',
    everyone: 'Todos',
    clients: 'Clientes',
    leads: 'Leads',
    contact: 'Contato',
    noReach: 'Sem e-mail nem telefone',
    none: 'Nenhum contato ainda',
    noneHint: 'Quem escreve pelo site ou pelo WhatsApp entra aqui. Você também pode cadastrar um cliente ou um lead.',
    noMatch: 'Nenhum contato com esses filtros',
    noMatchHint: 'Mude a busca ou limpe os filtros para ver todos.',
};

export const contactText = {
    since: (type: string, month: string) => `${type} desde ${month}`,
    more: 'Mais',
    moreLabel: 'Mais ações do contato',
    editTriage: 'Editar triagem',
    saveTriage: 'Salvar triagem',
    subjectHint: 'Um rótulo curto do que a pessoa pediu.',
    data: 'Dados do contato',
    edit: 'Editar',
    document: 'CPF ou CNPJ',
    documentToReview: (number: string) => `${number}: número antigo a conferir em Editar`,
    contactPerson: 'Pessoa de contato',
    address: 'Endereço',
    privacy: 'Autorizações e privacidade',
    revokedOn: (date: string) => `Revogada em ${date}`,
    erasureOn: (what: string, date: string) => `${what} em ${date}.`,
    revoke: 'Revogar',
    revokeTitle: 'Revogar esta autorização?',
    portalStatus: 'Situação do acesso',
    portalMail: 'E-mail do convite',
    portalMailFailed:
        'O e-mail do convite não chegou ao cliente. Confira o endereço cadastrado e use “Reenviar convite”.',
    portalFailed: 'Não foi possível concluir. Tente de novo.',
    portalNone: 'Este contato ainda não tem acesso ao portal.',
    portalInvite: 'Convidar para o portal',
    portalInviteAgain: 'Reenviar convite',
    portalActions: 'Ações do acesso ao portal',
    portalRevokeTitle: 'Revogar o acesso ao portal?',
    portalRevokeHint: 'A pessoa deixa de entrar no portal. Para voltar, precisa de um novo convite.',
    cancel: 'Cancelar',
};

export const clientCasesText = {
    title: 'Processos',
    none: 'Nenhum processo deste cliente que você possa ver.',
    create: 'Novo processo',
    generate: 'Gerar documento',
    noNumber: 'Sem número CNJ',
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
    timeline: 'Histórico',
    empty: 'Nenhuma interação registrada.',
    emptyHint: 'Ligações, e-mails, reuniões e notas ficam aqui, da mais recente à mais antiga.',
    composer: 'Registrar uma ligação, um e-mail, uma nota…',
    add: 'Registrar interação',
    kind: 'Tipo',
    correct: 'Corrigir',
    correction: 'Correção',
    corrected: 'Corrigido',
    saveCorrection: 'Registrar correção',
    correctionHelp: 'A correção gera um novo registro. O original permanece no histórico.',
    when: 'Data e hora',
    whenHint: 'Horário de Brasília.',
    direction: 'Direção',
    summary: 'Resumo',
    privacy: 'Registre somente o necessário. Omita dados sensíveis e detalhes de processos em segredo de justiça.',
    administrative: 'Registre apenas agendamentos, coleta de documentos ou contatos de saída para marcar um horário.',
    scheduling: 'Contato para marcar um horário',
    opportunity: 'Oportunidade (opcional)',
    opportunityRequired: 'Oportunidade em que você atua',
    noOpportunity: 'Sem vínculo',
    restricted: 'Registro restrito',
    cleared: 'Resumo removido após revogação da autorização.',
    saved: 'Interação registrada.',
    correctionSaved: 'Correção registrada.',
    older: 'Mostrar mais antigas',
    cancel: 'Cancelar',
};

export const contactMergeText = {
    open: 'Mesclar com outro contato',
    searchLabel: 'Contato de destino',
    searchHint: 'Nome, e-mail ou telefone.',
    search: 'Buscar',
    searching: 'Buscando…',
    empty: 'Nenhum contato encontrado.',
    failed: 'Não foi possível buscar os contatos. Tente novamente.',
    choose: 'Selecione o contato de destino',
    confirm: 'Confirmar mesclagem',
    notice: 'O contato atual será removido. Todos os registros vinculados serão transferidos para o contato selecionado. Se os dois têm CPF ou CNPJ diferentes, fica o do contato selecionado, também quando é um número antigo a conferir.',
    cancel: 'Cancelar',
};

/** Outbox states of the last portal invitation. */
export const portalMailLabels: Record<string, string> = {
    pending: 'Na fila de envio',
    processing: 'Enviando',
    sent: 'Enviado',
    failed: 'Não entregue',
    cancelled: 'Cancelado',
};
