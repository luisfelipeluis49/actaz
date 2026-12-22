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
    sealedNote:
        'Processos em segredo de justiça só aparecem aqui depois que um Administrador autoriza o monitoramento externo no próprio processo.',
    sealedBadge: 'Sigiloso · autorizado',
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
        confirmDisable: 'Desligar o monitoramento deste processo?',
        confirmDisableDetail: 'Os andamentos já recebidos continuam no processo.',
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
    sealed: {
        title: 'Segredo de justiça — Monitoramento externo',
        explanation:
            'Este processo tramita em segredo de justiça (Art. 189 do CPC). Com a autorização, o provedor de monitoramento recebe apenas o número CNJ do processo, nunca partes, títulos ou documentos.',
        notAuthorized: 'Monitoramento externo não autorizado',
        authorized: 'Monitoramento externo autorizado',
        revokedAt: 'Autorização anterior revogada em',
        adminOnly:
            'Somente um Administrador do escritório pode autorizar o monitoramento externo de um processo em segredo de justiça.',
        authorizedBy: 'Autorizado por',
        authorizedAt: 'Autorizado em',
        reason: 'Justificativa',
        authorize: 'Autorizar monitoramento externo',
        revoke: 'Revogar autorização',
        cancel: 'Cancelar',
        authorizeTitle: 'Autorizar monitoramento externo',
        authorizeIntro:
            'Somente o número CNJ de 20 dígitos será enviado ao provedor de monitoramento. A autorização fica registrada no histórico de auditoria e pode ser revogada a qualquer momento.',
        reasonHint: 'Entre 5 e 500 caracteres. Fica registrada de forma criptografada.',
        confirmAuthorize: 'Autorizar',
        revokeTitle: 'Revogar autorização',
        revokeIntro:
            'Revogar a autorização desliga imediatamente qualquer monitoramento ativo deste processo. Os andamentos já recebidos continuam no processo.',
        revokeReason: 'Motivo (opcional)',
        revokeReasonHint: 'Até 500 caracteres.',
        confirmRevoke: 'Revogar autorização',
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
