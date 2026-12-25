export const whatsappText = {
    admTitle: 'WhatsApp',
    admSubtitle: 'Conexão oficial da WhatsApp Business Platform (Cloud API) por escritório.',
    inboxTitle: 'WhatsApp',
    inboxSubtitle: 'Atendimentos recebidos via WhatsApp e respostas manuais dentro da janela de 24 horas.',
    connectionStatus: {
        connected: 'Conectado',
        disconnected: 'Desconectado',
        error: 'Salvo, mas ainda não conectado',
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
            'Um número ligado à API deixa de funcionar no aplicativo do WhatsApp no celular (o comum e o Business). Ligações e SMS continuam. Nunca use o seu número pessoal: use um número só do escritório, ou o número de teste da Meta.',
        tokenHidden:
            'Por segurança, os tokens salvos nunca são exibidos novamente. Preencha apenas se desejar substituí-los.',
        verifyTokenUnreadable:
            'O token de verificação guardado está ilegível. Digite outro aqui e use o mesmo na configuração do webhook na Meta.',
        lastWebhook: 'Último webhook recebido',
        configuredBy: 'Última atualização por',
        providerNotConfigured: 'Provedor WhatsApp não configurado (modo simulado ativo).',
    },
    check: {
        title: 'Status da conexão',
        again: 'Verificar de novo',
        savedNotConnected: 'Salvo, mas ainda não conectado.',
        keptConnected: 'A última verificação não terminou, e a conexão continua como estava.',
        saved: 'Dados salvos',
        number: 'Número conferido na Meta',
        numberHint: 'Compare o número e o nome com os do escritório antes de usar.',
        app: 'Aplicativo do token',
        subscribed: 'Conta inscrita no aplicativo',
        yesSince: (when: string) => `Sim, desde ${when}`,
        notYet: 'Ainda não',
        noWebhookYet: 'Nenhum até agora',
        simulated: 'Não se aplica (modo simulado)',
        by: (who: string, when: string) => `${who} em ${when}`,
        unreadable: (when: string) =>
            `Em ${when} chegou uma mensagem sem número de telefone, de um contato que usa nome de usuário no WhatsApp. O ActaZ ainda não registra essas mensagens: ela não aparece em CRM > WhatsApp.`,
        /* One sentence for each reason kept by the server (`CheckFailure::code`, and `not_checked` before the check). */
        reasons: {
            token_unreadable:
                'O token guardado está ilegível e não pode ser usado. Cole o token do usuário do sistema de novo e salve. Nada é enviado até lá.',
            not_checked: 'A Meta ainda não respondeu sobre estes dados. Use “Verificar de novo”.',
            token_invalid:
                'A Meta recusou o token: ele está errado, venceu ou foi revogado. Gere um token novo no usuário do sistema, salve-o aqui e verifique de novo.',
            missing_management:
                'O token não tem a permissão whatsapp_business_management. Gere um token novo marcando essa permissão.',
            missing_messaging:
                'O token não tem a permissão whatsapp_business_messaging. Gere um token novo marcando essa permissão.',
            no_access:
                'A Meta negou o acesso à conta com este token. Confira três coisas: o token tem as permissões whatsapp_business_management e whatsapp_business_messaging; em System users > Assign assets, o usuário recebeu o aplicativo, a conta do WhatsApp e a conta de mensagens; e a conta está no mesmo portfólio de negócios do aplicativo (para a conta de outro portfólio, a Meta exige antes o App Review do aplicativo).',
            app_not_assigned:
                'O token lê a conta, mas a Meta não deixou inscrever o aplicativo nela. Em System users > Assign assets, dê ao usuário o aplicativo (Manage app) e o controle total da conta de mensagens, gere o token de novo e verifique outra vez.',
            wrong_id:
                'A Meta não encontrou a conta informada. Confira o WABA ID e o Phone number ID, só com números, e se o usuário do sistema tem acesso à conta.',
            number_not_in_account:
                'Este Phone number ID não está na conta informada. Copie os dois IDs da mesma tela da Meta (WhatsApp > API Setup).',
            number_not_registered:
                'O número está na conta, mas ainda não foi registrado na Cloud API (a Meta o mostra como PENDING). Registre-o abaixo, com um PIN de 6 dígitos.',
            registration_pending:
                'A Meta aceitou o registro, mas ainda não mostra o número como conectado. Use “Verificar de novo” daqui a alguns minutos.',
            number_unavailable:
                'A Meta mostra o número como indisponível (desconectado, banido, excluído ou migrado). Veja a situação dele no WhatsApp Manager.',
            number_claimed: 'Não foi possível confirmar este número para este escritório. Confira o Phone number ID.',
            account_restricted:
                'A Meta restringiu ou desativou esta conta do WhatsApp. Veja o motivo no WhatsApp Manager.',
            rate_limited: 'A Meta limitou a quantidade de chamadas. Espere alguns minutos e verifique de novo.',
            meta_unavailable: 'A Meta está com uma falha temporária. Verifique de novo daqui a alguns minutos.',
            network:
                'Não foi possível falar com a Meta: falha de rede ou demora na resposta. Verifique de novo daqui a alguns minutos.',
            refused:
                'A Meta recusou o pedido por um motivo que o ActaZ não reconhece. Confira os dados e os passos desta página e verifique de novo.',
        } as Record<string, string>,
    },
    /* Compared with Meta's documentation on 25/12/2026; the links are in ADR 0057. */
    register: {
        title: 'Registrar o número na Meta',
        intro: 'O ActaZ pede o registro à Meta e, logo depois, verifica a conexão. O PIN é enviado uma vez e não fica guardado aqui.',
        warning:
            'Depois do registro, o número deixa de funcionar no aplicativo do WhatsApp no celular. Anote o PIN antes: ninguém consegue lê-lo depois, nem o ActaZ. A Meta aceita só 10 tentativas de registro em 72 horas.',
        pin: 'PIN de 6 dígitos',
        pinHint:
            'Se o número já tem a confirmação em duas etapas, digite o PIN que já existe. Se não tem, invente um: ele passa a ser o PIN do número. Se você já pediu o registro aqui, use o mesmo PIN. Nos números que a Meta já migrou, ela ignora o PIN, mas exige os 6 dígitos.',
        submit: 'Registrar número',
        submitting: 'Registrando…',
        confirmTitle: 'Registrar este número?',
        confirmDescription: (number: string) =>
            `O número ${number} deixa de funcionar no aplicativo do WhatsApp no celular. Confirme só se o PIN já está anotado: ninguém consegue lê-lo depois.`,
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
        testTitle: 'Para começar: o número de teste da Meta',
        testIntro:
            'A Meta dá um número de teste gratuito, já registrado. Com ele, pule os passos 1 e 6 da lista abaixo; o pagamento (passo 10) pode ficar para depois.',
        /* Compared with Meta's documentation on 25/12/2026; the links are in ADR 0057. */
        testSteps: [
            'Em developers.facebook.com/apps, abra o aplicativo e o API Setup. Copie o Phone number ID do número de teste e o Messaging account ID.',
            'No mesmo lugar, em To (para), adicione o número do seu celular e confirme-o. O número de teste só envia para os números dessa lista: fora dela a resposta falha com o erro 131030.',
            'Para uma primeira tentativa, serve o token que o API Setup gera, mas ele vence em cerca de um dia. Para durar mais, use o token de um usuário do sistema (passos 2 e 3), com a conta do WhatsApp e a conta de mensagens de teste.',
            'Faça os passos 5 e 7 a 9. Depois mande uma mensagem do seu celular para o número de teste: o seu celular continua funcionando como sempre.',
        ],
        stepsTitle: 'Como conectar o número',
        sharedApp:
            'O aplicativo da Meta e o webhook são desta instalação, não de cada escritório: os passos 7, 8 e 9 são feitos uma única vez, por quem administra o aplicativo. A conta do WhatsApp precisa estar no mesmo portfólio de negócios do aplicativo; para a conta de outro portfólio, a Meta exige antes a aprovação do aplicativo no App Review. Só são aceitas as mensagens do aplicativo cujo App Secret está configurado no servidor.',
        /* Compared with Meta's documentation on 25/12/2026; the links are in ADR 0057. */
        steps: [
            'No WhatsApp Manager (business.facebook.com), adicione o número do escritório à conta do WhatsApp e confirme-o com o código recebido por SMS ou ligação. O número não pode estar em uso no aplicativo do WhatsApp no celular: apague antes essa conta.',
            'Nas configurações do negócio, abra System users (usuários do sistema) e crie um usuário. Em Assign assets (atribuir ativos), dê a ele o aplicativo desta instalação (Manage app), a conta do WhatsApp e a conta de mensagens do escritório, com controle total. O acesso a uma conta não dá acesso à outra.',
            'No mesmo usuário, clique em Generate token (gerar token), escolha o aplicativo e a validade e marque as permissões business_management, whatsapp_business_management e whatsapp_business_messaging. Este é o “Token de acesso”. Quando a validade acabar, o envio para até você salvar um token novo.',
            'Em developers.facebook.com/apps, abra o aplicativo e, em WhatsApp > API Setup (nos aplicativos criados pelo caso de uso “Connect with customers through WhatsApp”: Use cases > Customize > API Setup), copie o Phone number ID (ID do número) e o Messaging account ID (ID da conta de mensagens, também chamado WABA ID).',
            'Invente o token de verificação e salve os dados no formulário desta página. Ao salvar, o ActaZ confere o token e o número na Meta e inscreve o aplicativo na conta. Compare o número e o nome que aparecerem.',
            'Registre o número na Cloud API. Se ele ainda não está registrado, a parte “Status da conexão” desta página pede um PIN de 6 dígitos e faz o registro na Meta. O PIN passa a ser o da confirmação em duas etapas do número; se ela já existe, use o PIN atual (a Meta o ignora nos números que já migrou). Anote-o: o ActaZ não o guarda. Se o WhatsApp Manager já mostra o número como Connected (conectado), não há nada a fazer aqui.',
            'No aplicativo da Meta, abra WhatsApp > Configuration (ou Use cases > Customize > Configuration). Cole o endereço acima em Callback URL, o token de verificação em Verify token e salve. A Meta chama o ActaZ na hora para conferir.',
            'Na lista de campos que aparece, assine o campo messages. É o único que o ActaZ usa.',
            'Publique o aplicativo (modo Live). No modo de desenvolvimento, a Meta deixa de enviar parte dos avisos.',
            'Na conta de mensagens, cadastre uma forma de pagamento. Sem ela, a Meta não envia as mensagens iniciadas pelo escritório (os lembretes) e, passadas as 1.000 mensagens gratuitas de atendimento do mês por número, também não entrega as respostas.',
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
        numberLeft: (name: string) =>
            `Este número não é mais o de ${name}. Quem escreve agora pode ser outra pessoa: o assistente a trata como desconhecida e não fala dos processos. Se o contato ainda usa este número, corrija o telefone no cadastro.`,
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
