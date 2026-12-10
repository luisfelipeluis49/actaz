// pt-BR strings for process monitoring ("Andamentos" and "Monitoramento", #70, ADR 0073).

export const processMonitoringPtBR = {
    pageTitle: 'Monitoramento de andamentos',
    intro: 'Acompanhe os andamentos dos processos do escritório por um provedor comercial. O provedor recebe apenas o número CNJ do processo, nunca partes, títulos ou documentos. Andamentos não criam prazos: cada um deve ser triado por uma pessoa.',
    notConfigured:
        'Monitoramento não configurado. Peça à administração para configurar o provedor antes de ligar o monitoramento.',
    enable: {
        title: 'Ligar monitoramento',
        case: 'Processo',
        choose: 'Escolha um processo',
        none: 'Não há processos judiciais com número CNJ válido disponíveis para monitorar.',
        submit: 'Ligar monitoramento',
    },
    list: {
        title: 'Processos monitorados',
        empty: 'Nenhum processo monitorado ainda.',
        hidden: 'Processos que você não pode ver não aparecem nesta lista.',
        court: 'Tribunal',
        lastChecked: 'Última verificação',
        never: 'Ainda não verificado',
        newMovements: 'Novos andamentos',
        active: 'Ativo',
        inactive: 'Desligado',
        failures: 'falhas seguidas',
        disable: 'Desligar',
        confirmDisable: 'Desligar o monitoramento deste processo? Os andamentos já recebidos continuam no processo.',
        open: 'Abrir processo',
    },
    section: {
        title: 'Andamentos',
        anchor: 'andamentos',
        notEnabled: 'Este processo não está sendo monitorado.',
        notConfigured: 'Monitoramento não configurado.',
        manage: 'Gerenciar monitoramento',
        empty: 'Nenhum andamento recebido ainda.',
        lastChecked: 'Última verificação',
        inactive: 'Monitoramento desligado.',
        baseline:
            'O histórico recebido na primeira verificação aparece como lido; somente andamentos posteriores chegam como novos.',
        markRead: 'Marcar como lido',
        triage: 'Triar',
        triageHint: 'Triar registra a decisão humana. Nenhum prazo é criado automaticamente.',
        registerDeadline: 'Registrar prazo',
    },
    status: {
        nova: 'Nova',
        lida: 'Lida',
        triada: 'Triada',
    } as Record<string, string>,
};

export function movementStatusLabel(status: string): string {
    return processMonitoringPtBR.status[status] ?? status;
}
