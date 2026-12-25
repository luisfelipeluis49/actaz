export const siteIdentityText = {
    unavailable: 'O atendimento on-line está indisponível no momento.',
    responsible: 'Responsável',
    chatbotNotice:
        'Este assistente serve apenas para triagem e agendamento. Não cole detalhes de processos, senhas ou credenciais judiciais.',
    assistantSettings: {
        title: 'Assistente do site com Gemini',
        mechanismLabel: 'Mecanismo de transferência internacional',
        mechanismOption:
            'Cláusulas-padrão contratuais da ANPD (Res. 19/2024), incorporadas aos termos de processamento de dados do Google',
        destinationLabel: 'Países de destino informados pelo escritório',
        destinationHelp:
            'A API do Gemini não publica o país usado para cada solicitação. Informe os destinos previstos e consulte os locais públicos de data centers do Google.',
        details:
            'Antes de ativar, o administrador deve preencher e salvar o mecanismo e os destinos. A confirmação de ativação registra a data e o usuário responsável.',
        sources: 'Consulte as fontes antes de confirmar:',
        gates: 'O envio só ocorre se a chave do Gemini e a confirmação de serviços pagos estiverem ativas na hospedagem e esta opção estiver ligada para o escritório.',
        enableAction: 'Confirmar e ativar o assistente',
        disableAction: 'Desativar o assistente',
        enabledStatus: 'Opt-in do escritório ativo.',
        disabledStatus: 'Opt-in do escritório inativo.',
        confirmed: 'Confirmação de transferência registrada em',
        notConfirmed: 'A confirmação da base de transferência ainda não foi registrada.',
        processorTermsLink: 'Termos de processamento de dados do Google',
        destinationLocationsLink: 'Localizações de data centers do Google',
        anpdResolutionLink: 'Resolução CD/ANPD nº 19/2024',
    },
    erpAiSettings: {
        title: 'IA no ERP (Assistente)',
        details:
            'Reutiliza o mecanismo de transferência internacional e os países de destino salvos acima. Ativar confirma o tratamento para os agentes internos do ERP.',
        enabledStatus: 'A IA no ERP está ativada para os usuários com permissão.',
        disabledStatus: 'A IA no ERP está desativada para este escritório.',
        enableAction: 'Ativar IA no ERP',
        disableAction: 'Desativar IA no ERP',
        confirmed: 'Confirmado para a IA no ERP em',
        notConfirmed: 'Confirmação da IA no ERP ainda não registrada.',
        autoRunTitle: 'Executar sem revisão de plano',
        autoRunDetails:
            'Quando ativo, planos somente de leitura são executados imediatamente sem aguardar aprovação prévia. Ações propostas (tarefas, Cofre e memória) continuam exigindo aprovação humana.',
        autoRunEnabledStatus: 'Execução automática de planos somente leitura ativa.',
        autoRunDisabledStatus: 'Revisão obrigatória do plano ativa (padrão).',
        autoRunEnableAction: 'Ativar execução sem revisão de plano',
        autoRunDisableAction: 'Exigir revisão de plano antes da execução',
        autoRunConfirmLabel:
            'Confirmo que planos somente de leitura serão executados automaticamente, sem revisão prévia de plano.',
        autoRunConfirmed: 'Execução automática confirmada em',
    },
    assistantPrivacy: {
        enabled:
            'O assistente está habilitado para este site e a configuração da hospedagem permite o envio ao Google.',
        disabled:
            'No momento, o assistente não está habilitado para este site e nenhuma mensagem é enviada ao Google. O envio depende do opt-in do administrador, dos dados de transferência completos e da configuração paga da hospedagem.',
        content:
            'Quando ativo, o servidor envia ao Google sua pergunta, as mensagens recentes da conversa e as informações públicas deste site. Dados informados no formulário de contato não são enviados ao assistente.',
        disclosureLead:
            'Somente quando a chave de API, a confirmação de serviços pagos da hospedagem e a habilitação deste escritório estiverem ativas, o processamento funciona assim:',
        processor:
            'O Google atua como operador do conteúdo enviado nos serviços pagos do Gemini. Segundo os termos pagos, o Google não usa perguntas e respostas para melhorar produtos, mas registra o conteúdo por até 55 dias para monitoramento de abuso, segurança e divulgações legais ou regulatórias obrigatórias. Conteúdo sinalizado pode ser analisado por profissionais autorizados.',
        destination:
            'O processamento pode ocorrer fora do Brasil. Os termos não indicam o destino usado por solicitação nem garantem uma região brasileira; permitem processamento ou armazenamento temporário em qualquer país onde o Google ou seus agentes mantenham instalações.',
        destinationConfigured: 'Destinos informados pelo escritório:',
        destinationMissing: 'Os países de destino ainda não foram configurados pelo escritório.',
        transfer:
            'Mecanismo de transferência informado pelo escritório, conforme o art. 33, II, “b”, da LGPD e os termos de processamento do Google:',
        transferMissing: 'O mecanismo de transferência ainda não foi configurado pelo escritório.',
        audit: 'A auditoria do escritório guarda somente metadados técnicos da chamada, como provedor, modelo, resultado, uso e identificador da solicitação; não guarda a pergunta ou a resposta.',
        warning:
            'Não cole detalhes de processos, senhas ou credenciais judiciais. Para tratar de uma situação específica, use o botão “Prefiro falar com a equipe”.',
        petition:
            'Além dos canais do escritório, você pode peticionar contra o controlador perante a Autoridade Nacional de Proteção de Dados (ANPD).',
        sources:
            'Fontes: termos pagos do Gemini, aditivo de proteção de dados do Google e Resolução CD/ANPD nº 19/2024.',
        paidTermsLink: 'Termos pagos do Gemini',
        processorTermsLink: 'Termos de processamento de dados do Google',
        destinationLocationsLink: 'Localizações de data centers do Google',
        anpdResolutionLink: 'Resolução CD/ANPD nº 19/2024',
    },
    settings: 'Identificação pública do site',
    website: {
        switchTitle: 'Site público',
        switchHelp:
            'Desligado, o endereço do escritório mostra só o login da equipe, o Portal do Cliente e a Política de Privacidade. Antes de ligar, preencha e salve a identificação pública e o conteúdo do site.',
        on: 'O site público está ligado.',
        off: 'O site público está desligado.',
        enable: 'Ligar o site público',
        disable: 'Desligar o site público',
        view: 'Ver o site',
        contentTitle: 'Conteúdo do site',
        contentHelp:
            'O site e o assistente usam só estes dados e a identificação pública. O que ficar em branco não aparece.',
        contentUnsaved:
            'Nada foi salvo ainda. O telefone e o endereço vieram do cadastro do escritório: confira antes de salvar.',
        phone: 'Telefone do escritório com DDD',
        email: 'E-mail do escritório',
        address: 'Endereço do escritório',
        hours: 'Horário de atendimento',
        areas: 'Áreas de atuação',
        areasHelp: 'Marque só as áreas que o escritório atende. Cada uma ganha uma página própria.',
        lawyers: 'Advogados no site',
        lawyersHelp:
            'Informe até 30 advogados que autorizaram a publicação, um por linha, com UF, número da OAB e nome. Exemplo: SP 12345 Nome Completo.',
        save: 'Salvar conteúdo do site',
    },
    missingTitle: 'O atendimento on-line do site está indisponível.',
    missing: {
        responsible_name: 'Nome da sociedade ou do advogado responsável',
        registrations: 'Pelo menos uma inscrição na OAB com UF',
        revocation_contact: 'E-mail ou telefone público para revogação de autorizações',
    },
    configure: 'Configurar identificação pública',
    publicationReady:
        'O formulário de contato e o agendamento estão disponíveis. O assistente também depende da opção abaixo e da configuração da hospedagem.',
    publicationHelp:
        'O site libera o formulário de contato e o agendamento quando o nome, a inscrição na OAB e um canal de privacidade estão preenchidos.',
    registrationsLabel: 'Inscrições na OAB',
    registrationsHelp: 'Informe até 10 inscrições, uma por linha, com a UF seguida do número. Exemplo: SP 12345.',
    revocationTitle: 'Canal público de privacidade',
    revocationHelp:
        'Informe pelo menos um canal para receber pedidos de revogação. Os dados serão publicados na Política de Privacidade.',
    email: 'E-mail público',
    phone: 'Telefone público com DDD',
    sendRevocation: 'Envie sua solicitação para',
    callRevocation: 'Ligue para',
    fallbackRevocation: 'Use o canal de atendimento informado pelo seu escritório.',
    save: 'Salvar identificação',
    saving: 'Salvando…',
    microsoftConnectorSettings: {
        title: 'Conector Microsoft 365 (OneDrive e SharePoint)',
        details:
            'Permite que usuários autorizados conectem suas contas Microsoft 365 via OAuth delegado para consultar e importar documentos para o Cofre. Desativar remove imediatamente todos os tokens salvos do escritório.',
        confirmed: 'Última confirmação registrada em',
        notConfirmed: 'Conector Microsoft 365 ainda não confirmado para este escritório.',
        enabledStatus: 'Status atual: ativo para o escritório.',
        disabledStatus: 'Status atual: desativado.',
        enableAction: 'Confirmar e ativar Microsoft 365',
        disableAction: 'Desativar Microsoft 365',
    },
    aiLimitsSettings: {
        title: 'Limites de IA',
        details:
            'Define a camada máxima de modelo permitida para o escritório, um orçamento mensal opcional de tokens e o classificador automático de complexidade.',
        confirmed: 'Última atualização registrada em',
        notConfirmed: 'Nenhum limite personalizado salvo; padrão em Raciocínio profundo sem limite mensal.',
        monthlyUsageLabel: 'Consumo no mês atual:',
        tokensSuffix: 'tokens',
        maxTierLabel: 'Nível máximo de modelo',
        tierOptions: [
            { value: 'fast', label: 'Rápido' },
            { value: 'balanced', label: 'Equilibrado' },
            { value: 'reasoning', label: 'Raciocínio profundo' },
        ],
        budgetLabel: 'Orçamento mensal de tokens (opcional)',
        budgetPlaceholder: 'Deixe em branco para ilimitado',
        classifierLabel: 'Ativar classificador automático de complexidade (Fast) sobre o texto do pedido',
        saveAction: 'Salvar limites de IA',
    },
    siteThemeSettings: {
        title: 'Aparência e tema do site público',
        details:
            'Personalize a paleta de cores, as fontes auto-hospedadas, o logotipo e o favicon do site institucional do escritório.',
        confirmed: 'Última atualização do tema registrada em',
        notConfirmed: 'Tema padrão ativo.',
        paletteLabel: 'Paleta de cores',
        customPaletteOption: 'Personalizado (hexadecimal)',
        primaryColorLabel: 'Cor primária (cabeçalho e rodapé)',
        accentColorLabel: 'Cor de destaque (botões e links)',
        surfaceColorLabel: 'Cor de fundo (superfície)',
        textColorLabel: 'Cor do texto principal',
        fontPairLabel: 'Combinação de fontes',
        saveAction: 'Salvar tema do site',
        resetAction: 'Restaurar tema padrão',
        contrastTitle: 'Verificação de contraste WCAG AA',
        contrastTextSurface: 'Texto sobre fundo (mín. 4,5:1):',
        contrastTextPrimary: 'Texto branco sobre primária (mín. 4,5:1):',
        contrastAccentSurface: 'Destaque sobre fundo (mín. 3,0:1):',
        contrastTextAccent: 'Texto do botão sobre destaque (mín. 4,5:1):',
        contrastPass: 'Aprovado',
        contrastFail: 'Insuficiente — ajuste as cores antes de salvar.',
        previewTitle: 'Pré-visualização ao vivo',
        previewHeading: 'Assessoria jurídica estratégica',
        previewBody: 'Exemplo de texto institucional com a paleta e as fontes selecionadas.',
        previewButton: 'Agende uma conversa',
        logoTitle: 'Logotipo do site',
        logoHelp:
            'PNG, JPEG ou WebP até 2 MB (16×16 a 2048×2048 px). SVG não é permitido; metadados EXIF são removidos.',
        logoUploadAction: 'Enviar logotipo',
        faviconTitle: 'Favicon do site (opcional)',
        faviconHelp: 'PNG, JPEG ou WebP até 512 KB (16×16 a 512×512 px).',
        faviconUploadAction: 'Enviar favicon',
        noLogo: 'Nenhum logotipo personalizado enviado (usando padrão).',
    },
} as const;
