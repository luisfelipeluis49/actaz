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
        submit: 'Entrar',
        logout: 'Sair',
    },
    emptyState: {
        badge: 'Módulo em implantação',
        hint: 'Nenhum registro cadastrado ainda. Este módulo será habilitado nas próximas etapas do roadmap.',
    },
} as const;
