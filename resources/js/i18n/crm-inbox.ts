/** Copy of the two inboxes of the CRM (#395): "Entradas" and WhatsApp. */

const ENTRY_POINTS: Record<string, string> = {
    contact_form: 'Formulário de contato',
    booking_form: 'Pedido de horário',
    chatbot_lead: 'Conversa no site',
    staff_triage: 'Triagem inicial',
    portal_request: 'Documento pedido no portal',
    whatsapp_thread: 'Conversa',
};

export const inboxText = {
    title: 'Entradas',
    /** `atLimit`: older entries may exist beyond the ones the server sent. */
    pending: (count: number, replies: number, atLimit: boolean) => {
        if (count === 0) return 'Nenhuma a tratar.';
        const waiting = replies > 0 ? `, ${replies} aguardando resposta` : '';
        return `${atLimit ? `As ${count} mais recentes a tratar` : `${count} a tratar`}${waiting}.`;
    },
    handled: (count: number, atLimit: boolean) => {
        if (count === 0) return 'Nenhuma tratada.';
        if (atLimit) return `As ${count} mais recentes.`;
        return count === 1 ? '1 tratada.' : `${count} tratadas.`;
    },
    filters: 'Filtrar entradas',
    lists: 'Situação das entradas',
    pendingList: 'A tratar',
    handledList: 'Tratadas',
    channel: 'Canal',
    allChannels: 'Todos',
    responsible: 'Responsável',
    everyone: 'Todos',
    mine: 'Comigo',
    unassigned: 'Sem responsável',
    duplicates: 'Possível duplicidade',
    replies: 'Aguarda resposta',
    list: 'Entradas, da mais recente à mais antiga',
    details: (name: string) => `Entrada de ${name}`,
    /** The server's code for where in the channel it came from; codes we do not know stay out of sight. */
    entryPoint: (code: string | null) => ENTRY_POINTS[code?.split(':')[0] ?? ''] ?? null,
    arrived: 'Chegou em',
    from: 'Veio por',
    handledBy: 'Tratada por',
    handledAt: (name: string | null, date: string) => (name ? `${name}, em ${date}` : date),
    duplicateNotice:
        'Esta pessoa pode já estar cadastrada. Se estiver, abra o contato e use “Mesclar com outro contato”.',
    take: 'Assumir',
    release: 'Sem responsável',
    handle: 'Marcar como tratada',
    reopen: 'Reabrir',
    open: 'Abrir',
    contact: 'Contato',
    contactHint: 'Histórico, oportunidades e autorizações',
    conversation: 'Conversa no WhatsApp',
    conversationHint: 'Mensagens e resposta',
    request: 'Solicitação no processo',
    requestHint: 'O documento que a pessoa enviou pelo portal',
    handledNotice: (name: string) => `Entrada de ${name} marcada como tratada.`,
    reopenedNotice: (name: string) => `Entrada de ${name} reaberta.`,
    assignedNotice: (name: string, member: string | null) =>
        member ? `Entrada de ${name} com ${member}.` : `Entrada de ${name} sem responsável.`,
    changed: 'Outra pessoa mudou esta entrada. A lista já está atualizada: confira e tente de novo.',
    failed: 'Não foi possível salvar. Tente de novo.',
    none: 'Tudo tratado',
    noneHint: 'Quem escreve pelo site, pelo WhatsApp ou pelo portal aparece aqui.',
    noneHandled: 'Nenhuma entrada tratada ainda',
    noMatch: 'Nenhuma entrada com esses filtros',
    noMatchHint: 'Mude ou limpe os filtros para ver as outras.',
};

export const chatText = {
    summary: (count: number, waiting: number) => {
        const threads = count === 1 ? '1 conversa' : `${count} conversas`;
        return `${threads}${waiting > 0 ? `, ${waiting} aguardando resposta` : ''}.`;
    },
    waiting: 'Aguarda resposta',
    conversation: (name: string) => `Conversa com ${name}`,
    openContact: 'Abrir contato',
    since: (moment: string) => `desde ${moment}`,
    today: 'Hoje',
    yesterday: 'Ontem',
    replyUntil: (moment: string) => `Você pode responder até ${moment}.`,
    template: 'Enviar modelo',
    templateTitle: 'Enviar modelo aprovado',
    send: 'Enviar resposta',
    keys: 'Enter envia, Shift + Enter quebra a linha.',
    none: 'Nenhuma conversa ainda',
    noneHint: 'As mensagens que chegam ao número do escritório aparecem aqui.',
    noMessages: 'Nenhuma mensagem nesta conversa.',
};
