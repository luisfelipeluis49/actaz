export function formatCurrencyBRL(cents: number): string {
    return new Intl.NumberFormat('pt-BR', {
        style: 'currency',
        currency: 'BRL',
    }).format(cents / 100);
}

export function formatDateBR(isoDate: string): string {
    const date = new Date(isoDate);
    if (Number.isNaN(date.getTime())) {
        return isoDate;
    }
    return new Intl.DateTimeFormat('pt-BR', {
        timeZone: 'America/Sao_Paulo',
    }).format(date);
}

export const ptBR = {
    appName: 'ActaZ',
    areas: {
        crm: 'CRM',
        law: 'Jurídico',
        adm: 'Administrativo',
    },
    auth: {
        title: 'Acesso ao ActaZ',
        subtitle: 'Entre com suas credenciais do escritório',
        email: 'E-mail',
        password: 'Senha',
        remember: 'Manter conectado',
        rememberHint:
            'Se o seu escritório definiu um limite de inatividade ou de duração da sessão, a senha será pedida de novo mesmo com esta opção marcada.',
        submit: 'Entrar',
        clientQuestion: 'É cliente do escritório?',
        clientPortal: 'Acesse o Portal do Cliente',
        logout: 'Sair',
    },
    emptyState: {
        badge: 'Módulo em implantação',
        hint: 'Nenhum registro cadastrado ainda. Este módulo será habilitado nas próximas etapas do roadmap.',
    },
    errors: {
        403: {
            title: 'Você não tem acesso a esta página',
            detail: 'Se precisar dela, peça a um administrador do escritório para liberar a permissão.',
        },
        404: {
            title: 'Página não encontrada',
            detail: 'O endereço pode estar errado, o registro pode ter sido apagado ou você não tem acesso a ele.',
        },
        409: { title: 'Os dados mudaram', detail: 'Recarregue a página e tente de novo.' },
        413: { title: 'Arquivo grande demais', detail: 'Volte e escolha um arquivo menor.' },
        419: { title: 'Sessão expirada', detail: 'Recarregue a página e tente de novo.' },
        422: { title: 'Não foi possível concluir', detail: 'Volte, confira os dados e tente de novo.' },
        429: { title: 'Muitas tentativas', detail: 'Aguarde um minuto e tente de novo.' },
        500: { title: 'Algo deu errado', detail: 'O erro foi registrado. Tente de novo em alguns minutos.' },
        503: { title: 'Serviço indisponível', detail: 'Tente de novo em alguns minutos.' },
        fallback: { title: 'Não foi possível concluir', detail: 'Volte e tente de novo.' },
    } as Record<number | 'fallback', { title: string; detail: string }>,
    errorActions: {
        back: 'Voltar',
        reload: 'Recarregar',
        home: {
            erp: { href: '/erp', label: 'Ir para o início' },
            portal: { href: '/portal', label: 'Ir para o portal' },
            login: { href: '/login', label: 'Ir para a entrada' },
            site: { href: '/', label: 'Ir para a página inicial' },
        },
    },
} as const;
