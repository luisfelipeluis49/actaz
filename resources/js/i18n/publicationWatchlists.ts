// pt-BR copy for DJEN monitoring by party name and custom terms (#217). Keys match the codes sent by the server.

export const watchlistBasePath = '/erp/juridico/publicacoes/monitoramento-nomes';

export const watchlistKindLabels: Record<string, string> = {
    contact: 'Cliente ou lead',
    custom_term: 'Termo personalizado',
};

export const hitFilterLabels: Record<string, string> = {
    pending_review: 'Aguardando análise',
    linked: 'Vinculados',
    dismissed: 'Descartados',
    all: 'Todos',
};

export const hitStatusLabels: Record<string, string> = {
    pending_review: 'Aguardando análise',
    linked: 'Vinculado',
    dismissed: 'Descartado',
};

export const contactTypeLabels: Record<string, string> = {
    lead: 'Lead',
    client: 'Cliente',
};

export const watchlistText = {
    pageTitle: 'Monitoramento por nome e termos',
    headTitle: 'Monitoramento por nome e termos — ActaZ',
    back: 'Voltar para publicações',
    intro: 'Acompanhe no DJEN publicações que citem o nome de clientes e leads do escritório ou termos personalizados com finalidade jurídica. Cada resultado precisa de revisão humana antes de ser vinculado.',
    disabled: {
        title: 'Busca automática no DJEN pausada',
        body: 'A sincronização em segundo plano por nomes e termos está pausada até a confirmação dos termos de uso do DJEN (#81). Você ainda pode cadastrar monitoramentos e revisar os resultados já capturados.',
    },
    lgpd: 'Finalidade limitada (LGPD, art. 6º, I e III): monitore apenas clientes e leads do escritório ou termos ligados a uma finalidade jurídica registrada. Não é permitido monitorar livremente terceiros.',
    retention:
        'Resultados não vinculados são excluídos automaticamente 30 dias após a captura. Resultados vinculados ficam no histórico do cliente ou processo.',
    homonym: 'Possível homônimo — confirme antes de vincular; nenhum processo ou prazo é criado automaticamente',
    watchlists: {
        title: 'Monitoramentos cadastrados',
        description: 'Nomes e termos procurados nas publicações do DJEN.',
        caption: 'Monitoramentos cadastrados',
        empty: 'Nenhum monitoramento cadastrado.',
        readOnly: 'Somente usuários com permissão de gestão podem alterar os monitoramentos.',
        columns: ['Tipo', 'Nome ou termo', 'Finalidade', 'Situação', 'Pendentes', 'Ações'],
        active: 'Ativo',
        paused: 'Pausado',
        pause: 'Pausar',
        resume: 'Retomar',
        remove: 'Excluir',
        noPurpose: '—',
        toggleFailed: 'Não foi possível alterar o monitoramento. Tente novamente.',
    },
    add: {
        open: 'Adicionar monitoramento',
        title: 'Novo monitoramento',
        description: 'Escolha um cliente ou lead do escritório, ou cadastre um termo com finalidade jurídica.',
        modeLegend: 'O que monitorar',
        modeContact: 'Cliente ou lead do escritório',
        modeContactHint: 'O termo monitorado é o nome cadastrado do contato.',
        modeTerm: 'Termo personalizado',
        modeTermHint: 'Exige justificativa da finalidade jurídica.',
        contactLabel: 'Cliente ou lead',
        contactPlaceholder: 'Selecione um contato',
        contactRequired: 'Selecione um contato do escritório.',
        noContacts: 'Nenhum cliente ou lead disponível para monitorar.',
        termLabel: 'Termo monitorado',
        termHint: 'Mínimo de 5 caracteres (exigência do DJEN).',
        termTooShort: 'O termo monitorado deve ter pelo menos 5 caracteres (mínimo exigido pelo DJEN).',
        purposeLabel: 'Finalidade jurídica',
        purposeHint: 'Explique por que o escritório precisa monitorar este termo (LGPD). Mínimo de 5 caracteres.',
        purposeTooShort:
            'Informe a finalidade jurídica (mínimo 5 caracteres) para monitorar um termo personalizado (LGPD).',
        submit: 'Salvar monitoramento',
        failed: 'Não foi possível salvar o monitoramento. Tente novamente.',
        cancel: 'Cancelar',
        close: 'Fechar',
    },
    remove: {
        title: 'Excluir monitoramento',
        description: (term: string) =>
            `Excluir o monitoramento de “${term}”? Os resultados não vinculados também serão removidos.`,
        linkedHint: 'Monitoramentos com resultados vinculados não podem ser excluídos; pause-os.',
        confirm: 'Excluir',
        cancel: 'Cancelar',
        close: 'Fechar',
        failed: 'Este monitoramento possui resultados vinculados. Pause o monitoramento em vez de excluí-lo.',
    },
    hits: {
        title: 'Resultados para revisão',
        description: 'Publicações do DJEN que citam um nome ou termo monitorado.',
        filtersLabel: 'Filtros de resultados',
        empty: 'Nenhum resultado neste filtro.',
        tribunal: 'Tribunal',
        caseNumber: 'Processo',
        availability: 'Disponibilização',
        matchedTerm: 'Termo encontrado',
        excerpt: 'Trecho da publicação',
        source: 'Ver publicação na fonte',
        sourceNewTab: '(abre em nova aba)',
        expires: (date: string) => `Excluído automaticamente em ${date} se não for vinculado.`,
        linkedContact: 'Contato vinculado',
        linkedCase: 'Processo vinculado',
        reviewedBy: (name: string, date: string) => `Analisado por ${name} em ${date}`,
        reviewedAt: (date: string) => `Analisado em ${date}`,
        link: 'Vincular resultado',
        dismiss: 'Descartar',
        dismissFailed: 'Não foi possível descartar o resultado. Recarregue a página.',
    },
    linkDialog: {
        title: 'Vincular resultado',
        description:
            'O vínculo apenas registra a publicação no cliente ou processo. Nenhum processo ou prazo é criado automaticamente.',
        confirm:
            'Confirmo que verifiquei possíveis homônimos e que esta publicação diz respeito ao cliente/processo selecionado',
        confirmRequired: 'Confirme a verificação de homônimos antes de vincular.',
        contactLabel: 'Cliente ou lead',
        contactPlaceholder: 'Nenhum contato',
        caseLabel: 'Processo',
        casePlaceholder: 'Nenhum processo',
        targetHint: 'Selecione um contato, um processo ou ambos.',
        targetRequired: 'Selecione um contato ou um processo para vincular.',
        submit: 'Vincular',
        cancel: 'Cancelar',
        close: 'Fechar',
        failed: 'Não foi possível vincular o resultado. Recarregue a página e tente novamente.',
    },
};
