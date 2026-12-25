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
    setup: {
        addressTitle: 'Endereço do webhook',
        addressHint:
            'É o endereço que a Meta usa para entregar ao ActaZ as mensagens recebidas. Vai no campo Callback URL.',
        addressLabel: 'Callback URL desta instalação',
        copy: 'Copiar o endereço do webhook',
        copied: 'Endereço copiado',
        verifyTokenHint:
            'Uma senha longa que você inventa. Salve aqui e cole a mesma no campo Verify token da Meta. Ela não é mostrada de novo: copie antes de salvar.',
        secretMissing:
            'Falta configurar no servidor o segredo do aplicativo da Meta (App Secret). Até lá as mensagens recebidas são recusadas: avise quem cuida da instalação.',
        stepsTitle: 'Como conectar o número',
        sharedApp:
            'O webhook é do aplicativo da Meta desta instalação, não de cada escritório. Os passos 5, 6 e 8 são feitos por quem administra esse aplicativo, uma única vez; o passo 7, para cada escritório. Só são aceitas as mensagens do aplicativo cujo App Secret está configurado no servidor.',
        steps: [
            'Em business.facebook.com, nas configurações do negócio, abra System users (usuários do sistema), crie um usuário e, em Assign assets (atribuir ativos), dê a ele o aplicativo desta instalação, com a permissão Manage app, e a conta do WhatsApp do escritório.',
            'No mesmo usuário, clique em Generate token (gerar token), escolha o aplicativo e a validade e marque as permissões business_management, whatsapp_business_management e whatsapp_business_messaging. Este é o “Token de acesso”. Quando a validade acabar, o envio para até você salvar um token novo.',
            'Em developers.facebook.com/apps, abra o aplicativo e, em WhatsApp > API Setup, copie o Phone number ID (ID do número) e o Messaging account ID (ID da conta, também chamado WABA ID).',
            'Invente o token de verificação e salve os dados no formulário desta página.',
            'No aplicativo da Meta, abra WhatsApp > Configuration (em aplicativos criados pelo caso de uso “Connect with customers through WhatsApp”: Use cases > Customize > Configuration). Cole o endereço acima em Callback URL, o token de verificação em Verify token e salve. A Meta chama o ActaZ na hora para conferir.',
            'Na lista de campos que aparece, assine o campo messages. É o único que o ActaZ usa.',
            'Inscreva o aplicativo na conta do WhatsApp do escritório: chamada POST /<WABA ID>/subscribed_apps da Graph API, com o token de acesso do passo 2. Sem isso as mensagens desta conta não chegam.',
            'Publique o aplicativo (modo Live). No modo de desenvolvimento, a Meta deixa de enviar parte dos avisos.',
            'Envie uma mensagem de um celular para o número e confira em CRM > WhatsApp. Esta página passa a mostrar a data em “Último webhook recebido”.',
        ],
    },
    actions: {
        save: 'Salvar conexão',
        disconnect: 'Desconectar',
        sendReply: 'Enviar resposta',
    },
    optIn: {
        statusRegistered: 'Opt-in registrado',
        statusMissing: 'Sem opt-in',
        statusOptedOut: 'Pediu para não receber mais mensagens',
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
        notConnected: 'O WhatsApp não está conectado',
        notConnectedHint: 'Nenhuma mensagem chega aqui até o número do escritório ser conectado.',
        askToConnect: 'Peça a quem administra o escritório para fazer a conexão.',
        connect: 'Abrir a configuração do WhatsApp',
        selectThread: 'Selecione uma conversa para visualizar as mensagens.',
        windowOpen: 'Janela de 24h aberta',
        windowClosed: 'Janela de 24h expirada',
        optedOut: 'Opt-out ativo (não enviar)',
        needsHuman: 'Aguarda resposta',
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
