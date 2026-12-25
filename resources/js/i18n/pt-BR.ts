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
        forgotPassword: 'Esqueci minha senha',
        backToLogin: 'Voltar para o acesso',
        clientQuestion: 'É cliente do escritório?',
        clientPortal: 'Acesse o Portal do Cliente',
        logout: 'Sair',
    },
    passwordRecovery: {
        requestTitle: 'Esqueci minha senha',
        requestSubtitle:
            'Informe o e-mail com que você entra no ActaZ. Enviaremos um link para escolher uma nova senha.',
        requestSubmit: 'Enviar link',
        resetTitle: 'Nova senha',
        resetSubtitle: 'Depois de salvar, todos os seus dispositivos saem do ActaZ e você entra com a nova senha.',
        account: 'Conta',
        newPassword: 'Nova senha',
        newPasswordHint: 'Pelo menos 8 caracteres. O seu escritório pode exigir mais.',
        confirmPassword: 'Repita a nova senha',
        resetSubmit: 'Salvar nova senha',
        noLink: 'Abra esta página pelo link do e-mail. Se ele não funciona mais, peça um novo.',
        askAgain: 'Pedir um novo link',
    },
    accessEnded: {
        suspendedTitle: 'Acesso suspenso',
        suspendedText:
            'O seu acesso ao escritório está suspenso. Para saber o motivo ou voltar a entrar, fale com um administrador do escritório.',
        endedTitle: 'Acesso encerrado',
        endedText:
            'O seu acesso a este escritório terminou. Se isso não era esperado, fale com um administrador do escritório.',
        otherFirm: 'Se você também trabalha em outro escritório, entre novamente para continuar nele.',
        signIn: 'Entrar novamente',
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
