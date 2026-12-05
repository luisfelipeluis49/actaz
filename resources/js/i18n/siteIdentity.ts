export const siteIdentityText = {
    unavailable: 'O atendimento on-line está indisponível no momento.',
    responsible: 'Responsável',
    chatbotNotice:
        'Este assistente serve apenas para triagem e agendamento. Não cole detalhes de processos, senhas ou credenciais judiciais.',
    assistantSettings: {
        title: 'Assistente do site com Gemini',
        enable: 'Ativar o assistente do site e confirmar a base para transferência internacional',
        details:
            'Antes de enviar dados pessoais, o escritório precisa verificar e documentar a base legal e o mecanismo de transferência aplicáveis. Para transferências pelo art. 33, II, “b”, da LGPD, o Anexo 3C do DPA do Google prevê as cláusulas-padrão brasileiras da Resolução CD/ANPD nº 19/2024 conforme a entidade contratante e a rota de transferência.',
        sources: 'Consulte os termos aplicáveis antes de confirmar:',
        gates: 'O envio só ocorre se a chave do Gemini e a confirmação de serviços pagos estiverem ativas na hospedagem e esta opção estiver ligada para o escritório.',
        confirmed: 'Base de transferência confirmada em',
        notConfirmed: 'A confirmação da base de transferência ainda não foi registrada.',
    },
    assistantPrivacy: {
        enabled:
            'O assistente está habilitado para este site. Ele só envia conteúdo ao Google quando também estão ativas a chave de API e a confirmação de uso pago na hospedagem.',
        disabled:
            'No momento, o assistente não está habilitado para este site e nenhuma mensagem é enviada ao Google. O envio só ocorre após habilitação pelo administrador do escritório e se a chave de API e a confirmação de uso pago estiverem ativas na hospedagem.',
        content:
            'Quando ativo, o servidor envia ao Google sua pergunta, as mensagens recentes da conversa e as informações públicas deste site. Dados informados no formulário de contato não são enviados ao assistente.',
        disclosureLead:
            'Somente quando a chave de API, a confirmação de serviços pagos da hospedagem e a habilitação deste escritório estiverem ativas, o processamento funciona assim:',
        processor:
            'O Google atua como operador do conteúdo enviado nos serviços pagos do Gemini. Segundo os termos pagos, o Google não usa perguntas e respostas para melhorar produtos, mas registra o conteúdo por até 55 dias para monitoramento de abuso, segurança e divulgações legais ou regulatórias obrigatórias. Conteúdo sinalizado pode ser analisado por profissionais autorizados.',
        destination:
            'O processamento pode ocorrer fora do Brasil. Os termos não enumeram países específicos: permitem processamento ou armazenamento temporário em qualquer país onde o Google ou seus agentes mantenham instalações. A API por chave não garante uma região brasileira de processamento.',
        transfer:
            'A transferência internacional é baseada no art. 33, II, “b”, da LGPD e nas cláusulas-padrão contratuais brasileiras aprovadas pela Resolução CD/ANPD nº 19/2024 quando aplicáveis. O Anexo 3C do aditivo de proteção de dados do Google define a aplicação conforme o endereço das partes e a solução de transferência disponível; o administrador do escritório registra que verificou e documentou a base e o mecanismo aplicáveis ao contrato do escritório.',
        audit: 'A auditoria do escritório guarda somente metadados técnicos da chamada, como provedor, modelo, resultado, uso e identificador da solicitação; não guarda a pergunta ou a resposta.',
        petition:
            'Além dos canais do escritório, você pode peticionar contra o controlador perante a Autoridade Nacional de Proteção de Dados (ANPD).',
        sources:
            'Fontes: termos pagos do Gemini, aditivo de proteção de dados do Google e Resolução CD/ANPD nº 19/2024.',
    },
    settings: 'Identificação pública do site',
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
} as const;
