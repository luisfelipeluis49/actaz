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
    },
};

export function formatDateBr(isoDate: string): string {
    const parts = isoDate.split('-');
    if (parts.length !== 3) return isoDate;
    return `${parts[2]}/${parts[1]}/${parts[0]}`;
}
