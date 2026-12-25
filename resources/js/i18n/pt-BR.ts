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
        404: 'Página não encontrada',
        419: 'Sessão expirada. Recarregue a página e tente novamente.',
        429: 'Muitas tentativas. Aguarde um minuto e tente novamente.',
        500: 'Erro interno do servidor',
        503: 'Serviço temporariamente indisponível',
        fallback: 'Não foi possível concluir a solicitação',
    } as Record<number | 'fallback', string>,
} as const;
