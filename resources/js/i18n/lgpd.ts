export const lgpdText = {
    pageTitle: 'Solicitações LGPD',
    pageSubtitle:
        'Registro de pedidos de titulares de dados (art. 18 da Lei 13.709/2018), prazos de 15 dias e respostas.',
    overdueBadge: 'Em atraso',
    simplifiedBadge: 'Resposta simplificada imediata',
    requestTypes: {
        confirmacao: 'Confirmação de tratamento',
        acesso: 'Acesso aos dados',
        correcao: 'Correção de dados',
        anonimizacao_bloqueio_eliminacao: 'Anonimização, bloqueio ou eliminação',
        portabilidade: 'Portabilidade',
        eliminacao: 'Eliminação (consentimento)',
        informacao_compartilhamento: 'Informação sobre compartilhamento',
        revogacao_consentimento: 'Revogação de consentimento',
    } as Record<string, string>,
    portalRequestTypes: [
        { value: 'acesso', label: 'Acesso aos meus dados' },
        { value: 'portabilidade', label: 'Portabilidade (cópia estruturada)' },
        { value: 'correcao', label: 'Correção de dados cadastrais' },
        { value: 'eliminacao', label: 'Eliminação / anonimização' },
        { value: 'revogacao_consentimento', label: 'Revogação de consentimento' },
    ],
    channels: {
        manual: 'Atendimento manual',
        website_form: 'Formulário do site',
        website_chatbot: 'Assistente do site',
        whatsapp: 'WhatsApp',
        client_portal: 'Portal do Cliente',
    } as Record<string, string>,
    statuses: {
        recebida: 'Recebida',
        identidade_pendente: 'Identidade pendente',
        em_analise: 'Em análise',
        atendida: 'Atendida',
        negada_parcial: 'Atendida parcialmente / retenção legal',
        negada: 'Recusada',
        cancelada: 'Cancelada',
    } as Record<string, string>,
    events: {
        created: 'Solicitação registrada',
        identity_verified: 'Identidade do titular confirmada',
        status_changed: 'Situação alterada',
        export_requested: 'Cópia dos dados pedida',
        export_ready: 'Cópia dos dados pronta',
        export_failed: 'A cópia dos dados falhou',
        export_downloaded: 'Cópia dos dados baixada',
        deletion_executed: 'Decisão de eliminação aplicada',
        response_sent: 'Resposta registrada',
        interim_response_sent: 'Resposta provisória registrada',
        decided_alone: 'Decisão sem uma segunda pessoa',
        correction_recorded: 'Correção dos dados aplicada',
        consent_revoked: 'Consentimentos revogados',
    } as Record<string, string>,
    leftOut: {
        confidential: 'Registros confidenciais que ficam fora da cópia:',
        noConfidential: 'Nenhum registro confidencial fica fora da cópia.',
        sealed: 'Registros sob segredo de justiça, se houver, também ficam fora e não são contados aqui.',
    },
    decisionMissing: {
        title: 'Falta a decisão sobre a eliminação',
        decide: 'A solicitação continua aberta até a decisão acima ser executada. Se você escrever a resposta aqui, ela é salva junto com a decisão e só depois pode ser enviada.',
        other: 'A solicitação continua aberta. Outro membro com a permissão lgpd.gerir precisa registrar a decisão antes de a resposta final ser enviada.',
    },
    alone: {
        title: 'Você decide sem uma segunda pessoa',
        text: 'Você registrou este pedido, e ninguém mais no escritório tem a permissão lgpd.gerir. Explique por que decide sem outra pessoa: o motivo fica no histórico do pedido.',
        label: 'Motivo para decidir sem uma segunda pessoa',
    },
    interim: {
        title: 'Resposta provisória',
        portal: 'Avise o titular agora, sem esperar a decisão. O texto aparece no Portal do Cliente, e o pedido continua aberto até a decisão e a resposta final.',
        manual: 'Avise o titular agora, sem esperar a decisão. O texto fica registrado para envio manual, e o pedido continua aberto até a decisão e a resposta final.',
        label: 'Texto da resposta provisória',
        send: 'Registrar e enviar resposta provisória',
        sent: 'Última resposta provisória, registrada em',
    },
    answerMissing: {
        badge: 'Falta responder',
        title: 'O titular ainda não recebeu a resposta',
        text: 'A decisão foi registrada, mas o pedido só termina com a resposta final abaixo. O prazo legal continua a contar.',
    },
    exportStatuses: {
        pending: 'Na fila de geração',
        processing: 'Gerando pacote ZIP...',
        ready: 'Pacote pronto para download',
        failed: 'Falha na geração',
        expired: 'Link expirado',
    } as Record<string, string>,
    portal: {
        navTitle: 'Meus dados',
        title: 'Meus dados (LGPD)',
        subtitle:
            'Acompanhe ou registre solicitações previstas no art. 18 da LGPD. Prazo legal de resposta completa: até 15 dias.',
        newRequestTitle: 'Nova solicitação',
        submitLabel: 'Registrar solicitação',
        requestsTitle: 'Minhas solicitações',
        empty: 'Nenhuma solicitação registrada até o momento.',
        downloadExport: 'Baixar pacote de dados (ZIP)',
        interim: 'Resposta provisória: o pedido ainda está em análise.',
    },
};

/** The history of a request never shows the code of an event. */
export function lgpdEventLabel(code: string): string {
    return lgpdText.events[code] ?? 'Outro registro da solicitação';
}

export function formatDateBr(isoDate: string): string {
    const parts = isoDate.split('-');
    if (parts.length !== 3) return isoDate;
    return `${parts[2]}/${parts[1]}/${parts[0]}`;
}
