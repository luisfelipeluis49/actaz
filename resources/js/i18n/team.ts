/** Leaving the firm, and lost second factors, on /adm/users (#519). */
export const teamText = {
    cancel: 'Cancelar',
    loading: 'Contando o trabalho em aberto…',
    loadFailed: 'Não foi possível contar o trabalho em aberto.',
    tryAgain: 'Tentar de novo',
    partial: 'Os números contam só o que você pode ver.',
    nobody: 'Sem responsável',
    choose: 'Escolha…',
    noSuccessor: 'Ninguém do escritório pode assumir. Dê antes a outro membro um perfil que gerencie processos.',
    removal: {
        title: (name: string) => `Remover ${name} do escritório?`,
        description:
            'O acesso é encerrado, as credenciais pessoais no cofre são excluídas e o nome e o e-mail nos registros passam a um pseudônimo. Esta ação não pode ser desfeita.',
        nothingOpen: 'Esta pessoa não tem trabalho em aberto.',
        handOver: 'Quem assume o trabalho em aberto?',
        handOverHint: 'O que já foi concluído continua no histórico.',
        givesAccess: 'A pessoa escolhida passa a ver os processos confidenciais que receber.',
        alsoEnds:
            'Também terminam os vínculos de supervisão e de assistente com esta pessoa. Os relatórios agendados só com o trabalho dela são pausados.',
        confirm: 'Remover',
    },
    leftWork: {
        note: 'Ainda é responsável por trabalho em aberto.',
        open: 'Transferir trabalho',
        openFor: (name: string) => `Transferir o trabalho de ${name}`,
        title: (name: string) => `Transferir o trabalho de ${name}?`,
        description: 'Esta pessoa já saiu do escritório e ainda consta como responsável.',
        confirm: 'Transferir',
    },
    suspension: {
        nothingOpen: 'Sem trabalho em aberto.',
        stays: (work: string) =>
            `Em aberto com esta pessoa: ${work}. A suspensão não transfere nada; só as oportunidades ficam sem responsável.`,
    },
    work: {
        cases: { label: 'Processos', one: 'processo', many: 'processos' },
        deadlines: { label: 'Prazos', one: 'prazo', many: 'prazos' },
        tasks: { label: 'Tarefas', one: 'tarefa', many: 'tarefas' },
        agenda: { label: 'Compromissos, audiências e perícias', one: 'compromisso', many: 'compromissos' },
        obligations: { label: 'Vencimentos e obrigações', one: 'vencimento', many: 'vencimentos' },
        opportunities: { label: 'Oportunidades', one: 'oportunidade', many: 'oportunidades' },
        messages: { label: 'Mensagens recebidas', one: 'mensagem', many: 'mensagens' },
    },
    twoFactor: {
        open: 'Redefinir 2FA',
        openFor: (name: string) => `Redefinir 2FA de ${name}`,
        title: (name: string) => `Redefinir a verificação em duas etapas de ${name}?`,
        description:
            'Use quando a pessoa perdeu o celular e os códigos de recuperação. Confirme antes, por telefone ou pessoalmente, que o pedido é dela. Ela será desconectada de todos os dispositivos e avisada por e-mail.',
        reason: 'Motivo',
        password: 'Sua senha',
        code: 'Seu código de verificação',
        codeHint: 'Do seu aplicativo autenticador, ou um código de recuperação seu.',
        confirm: 'Redefinir',
    },
} as const;

export type WorkKind = keyof typeof teamText.work;

/** "2 prazos". */
export function countOf(kind: WorkKind, count: number): string {
    const words = teamText.work[kind];
    return `${count} ${count === 1 ? words.one : words.many}`;
}
