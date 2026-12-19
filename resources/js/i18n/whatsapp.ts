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
    optIn: {
        statusRegistered: 'Opt-in registrado',
        statusMissing: 'Sem opt-in',
        statusOptedOut: 'Opt-out ativo',
        registeredAt: 'Opt-in registrado em',
        optedOutAt: 'Opt-out solicitado em',
        record: 'Registrar opt-in',
        regrant: 'Reativar opt-in',
        dialogTitle: 'Registrar consentimento para WhatsApp',
        regrantDialogTitle: 'Reativar consentimento após opt-out',
        dialogDescription:
            'Registre o consentimento do contato para receber mensagens do escritório pelo WhatsApp (LGPD, ADR 0057).',
        regrantDescription:
            'Este contato pediu para não receber mensagens (opt-out). Só reative com um novo consentimento expresso e informe a evidência abaixo (LGPD, ADR 0057).',
        evidenceLabel: 'Evidência do consentimento',
        evidenceHint:
            'Descreva como e quando o consentimento foi obtido (ex.: termo assinado em 18/12/2026, solicitação por e-mail). Máximo de 500 caracteres.',
        evidenceRequired: 'Informe a evidência do novo consentimento para reativar o opt-in.',
        confirmRegrant: 'Confirmo que o contato concedeu novo consentimento expresso após o opt-out.',
        confirmRegrantRequired: 'Confirme a reautorização para reativar o opt-in.',
        submit: 'Salvar opt-in',
        submitRegrant: 'Reativar opt-in',
        cancel: 'Cancelar',
        close: 'Fechar',
    },
    templates: {
        heading: 'Enviar modelo aprovado (pt_BR)',
        description:
            'Modelos neutros de utilidade, revisados pelo escritório. Podem ser enviados mesmo com a janela de 24 horas expirada.',
        disabledOptOut:
            'Envio de modelos bloqueado: o contato solicitou opt-out. Reative o opt-in somente com novo consentimento.',
        disabledNoOptIn:
            'Envio de modelos indisponível: registre o opt-in do contato antes de enviar mensagens fora da janela de 24 horas.',
        empty: 'Nenhum modelo aprovado disponível.',
        selectLabel: 'Modelo',
        selectPlaceholder: 'Selecione um modelo…',
        previewLabel: 'Pré-visualização da mensagem',
        send: 'Enviar modelo',
        sending: 'Enviando…',
        selectRequired: 'Selecione um modelo aprovado para envio.',
        paramControlChars: 'O parâmetro não pode conter quebras de linha ou caracteres de controle.',
    },
    media: {
        download: 'Baixar anexo no Cofre',
        rejected: 'Mídia rejeitada (formato/tamanho)',
        failed: 'Falha ao baixar mídia',
        kinds: {
            pdf: 'PDF',
            image: 'Imagem',
            audio: 'Áudio',
            video: 'Vídeo',
            document: 'Documento',
        },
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
