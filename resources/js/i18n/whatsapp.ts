export const whatsappText = {
    admTitle: 'WhatsApp',
    admSubtitle: 'Conexão oficial da WhatsApp Business Platform (Cloud API) por escritório.',
    inboxTitle: 'WhatsApp',
    inboxSubtitle: 'Atendimentos recebidos via WhatsApp e respostas manuais dentro da janela de 24 horas.',
    connectionStatus: {
        connected: 'Conectado',
        disconnected: 'Desconectado',
        error: 'Erro',
        notConfigured: 'Não configurado',
    },
    fields: {
        wabaId: 'WABA ID (Conta Comercial)',
        phoneNumberId: 'Phone Number ID',
        displayPhoneNumber: 'Número de exibição',
        accessToken: 'Token de acesso (System User)',
        verifyToken: 'Token de verificação do webhook',
    },
    hints: {
        dedicatedNumber:
            'Utilize um número dedicado à Cloud API. A coexistência com o aplicativo móvel WhatsApp Business não é suportada.',
        tokenHidden:
            'Por segurança, os tokens salvos nunca são exibidos novamente. Preencha apenas se desejar substituí-los.',
        lastWebhook: 'Último webhook recebido',
        configuredBy: 'Última atualização por',
        providerNotConfigured: 'Provedor WhatsApp não configurado (modo simulado ativo).',
    },
    actions: {
        save: 'Salvar conexão',
        disconnect: 'Desconectar',
        sendReply: 'Enviar resposta',
    },
    inbox: {
        noThreads: 'Nenhuma conversa recebida pelo WhatsApp até o momento.',
        selectThread: 'Selecione uma conversa para visualizar as mensagens.',
        windowOpen: 'Janela de 24h aberta',
        windowClosed: 'Janela de 24h expirada',
        optedOut: 'Opt-out ativo (não enviar)',
        needsHuman: 'Aguardando atendimento humano',
        replyPlaceholder: 'Digite sua resposta em português...',
        replyDisabledOptOut: 'Este contato solicitou o cancelamento de mensagens (SAIR/PARAR).',
        replyDisabledWindow: 'A janela de 24 horas expirou. Mensagens livres não podem ser enviadas fora da janela.',
        senderKind: {
            contact: 'Contato',
            assistant: 'Assistente IA',
            staff: 'Equipe',
            system: 'Sistema',
        },
    },
} as const;
