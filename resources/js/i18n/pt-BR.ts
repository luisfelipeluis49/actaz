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
        404: 'Página não encontrada',
        419: 'Sessão expirada. Recarregue a página e tente novamente.',
        429: 'Muitas tentativas. Aguarde um minuto e tente novamente.',
        500: 'Erro interno do servidor',
        503: 'Serviço temporariamente indisponível',
        fallback: 'Não foi possível concluir a solicitação',
    } as Record<number | 'fallback', string>,
} as const;
