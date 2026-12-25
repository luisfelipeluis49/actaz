// pt-BR strings for expiration and obligation alerts ("Vencimentos", #68, ADR 0067).

/** `2026-12-31` → `31/12/2026`. Dates from the server are civil dates (no time zone). */
export function formatDueDateBR(iso: string): string {
    const [year, month, day] = iso.split('-');
    return year && month && day ? `${day}/${month}/${year}` : iso;
}

export const vencimentosStrings = {
    title: 'Vencimentos',
    intro: 'Datas que importam para documentos e contratos: renovações, validade de procurações e certidões, obrigações de pagamento e de entrega. Não são prazos processuais: não usam o calendário forense nem o motor de prazos. Os alertas aparecem nas notificações do sistema para o responsável e para a equipe do processo.',
    exportCsv: 'Exportar CSV',
    truncated: (shown: number, total: number) =>
        `Mostrando ${shown} de ${total} vencimentos. Use os filtros ou exporte o CSV.`,
    filters: {
        label: 'Filtros de vencimentos',
        kind: 'Tipo',
        anyKind: 'Todos os tipos',
        responsible: 'Responsável',
        anyResponsible: 'Qualquer responsável',
        me: 'Meus vencimentos',
        none: 'Sem responsável',
        case: 'Processo',
        anyCase: 'Qualquer processo',
        status: 'Situação',
        open: 'Em aberto',
        all: 'Todos',
        apply: 'Filtrar',
    },
    create: {
        heading: 'Novo vencimento',
        kind: 'Tipo',
        title: 'Título',
        titlePlaceholder: 'Ex.: Renovação do contrato de locação',
        dueOn: 'Data de vencimento',
        recurrence: 'Recorrência',
        recurrenceNone: 'Não se repete',
        recurrenceMonthly: 'Mensal',
        recurrenceYearly: 'Anual',
        recurrenceCustom: 'A cada N dias',
        interval: 'Intervalo em dias',
        endsOn: 'Repetir até (opcional)',
        leadDays: 'Avisar quantos dias antes (separados por vírgula)',
        case: 'Processo vinculado (opcional)',
        noCase: 'Nenhum processo',
        responsible: 'Responsável',
        noResponsible: 'Sem responsável',
        notes: 'Observações (opcional)',
        submit: 'Cadastrar vencimento',
    },
    groups: {
        overdue: 'Vencidos',
        week: 'Esta semana',
        thirty: 'Próximos 30 dias',
        later: 'Depois',
        closed: 'Encerrados',
    },
    empty: 'Nenhum vencimento neste filtro.',
    emptyHint: 'Cadastre uma validade, renovação ou obrigação para que o responsável seja avisado antes da data.',
    columns: {
        item: 'Vencimento',
        due: 'Data',
        responsible: 'Responsável',
        status: 'Situação',
        actions: 'Ações',
    },
    daysText: (days: number) => {
        if (days === 0) return 'vence hoje';
        if (days > 0) return `vence em ${days} ${days === 1 ? 'dia' : 'dias'}`;
        const overdue = -days;
        return `vencido há ${overdue} ${overdue === 1 ? 'dia' : 'dias'}`;
    },
    statusLabel: {
        aberta: 'Em aberto',
        cumprida: 'Cumprida',
        renovada: 'Renovada',
        cancelada: 'Cancelada',
    } as Record<string, string>,
    noResponsibleBadge: 'Sem responsável ativo',
    snoozedUntil: (date: string) => `Adiado até ${date}`,
    actions: {
        done: 'Marcar como cumprida',
        renew: 'Renovar',
        cancel: 'Cancelar',
        snooze: 'Adiar alertas',
        reassign: 'Reatribuir',
        save: 'Salvar',
        close: 'Fechar',
        nextDue: 'Nova data de vencimento',
        nextDueHint: 'Obrigatória para um vencimento que não se repete.',
        reason: 'Motivo',
        reasonRequired: 'Informe o motivo.',
        until: 'Adiar até',
        newResponsible: 'Novo responsável',
    },
};
