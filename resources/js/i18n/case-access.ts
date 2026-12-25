/** Who may see a case that is not sealed (#519, ADR 0064), and cases that share a CNJ number. */

export type OpenLevel = 'normal' | 'confidencial';

export const levelLabels: Record<OpenLevel, string> = { normal: 'Normal', confidencial: 'Confidencial' };

/** The levels in the history, where a case may have been sealed. */
export const historyLevelLabels: Record<string, string> = { ...levelLabels, sigiloso: 'Segredo de justiça' };

/** What each level means, in one sentence. */
export const levelMeanings: Record<OpenLevel, string> = {
    normal: 'Todas as pessoas do escritório que podem ver processos veem este.',
    confidencial:
        'Só veem este processo o responsável, a equipe, os perfis que veem todos (como o de administrador) e quem tem um acesso emergencial ativo. Os acessos ficam registrados.',
};

/** Where a level is chosen and where a case is released to its client (ADR 0060). */
export const whatsappLevelNote = 'O assistente do WhatsApp só fala sobre processos do nível “normal”.';

export const accessText = {
    title: 'Quem pode ver este processo',
    level: 'Nível de confidencialidade',
    changeLevel: 'Alterar nível',
    saveLevel: 'Salvar nível',
    saving: 'Salvando…',
    reason: 'Motivo da redução',
    reasonHint: 'Fica no histórico do processo, para quem pode vê-lo. Não escreva nomes nem dados do cliente.',
    raising:
        'Quem não está na equipe deixa de ver o processo, a não ser que o perfil veja todos ou que tenha um acesso emergencial ativo. Um processo liberado no portal continua visível para o cliente dele, mas o assistente do WhatsApp deixa de falar sobre ele. Você e o responsável entram na equipe.',
    people: 'Pessoas com acesso',
    add: 'Adicionar à equipe',
    person: 'Pessoa',
    adding: 'Adicionando…',
    remove: 'Remover',
    removeLabel: (name: string) => `Remover ${name} da equipe`,
    removeTitle: (name: string) => `Remover ${name} da equipe?`,
    removeHint:
        'Esta pessoa deixa de ver o processo, os prazos e os documentos dele, a menos que o perfil dela veja todos os processos.',
    removeSelf: 'Você deixa de ver o processo, a menos que o seu perfil veja todos.',
    readOnly:
        'O nível e a equipe são alterados por quem edita processos e é responsável, está na equipe ou tem um perfil que vê todos. O acesso emergencial não permite isso.',
    choose: 'Selecione…',
    withoutAccess: 'sem acesso agora: pessoa suspensa ou sem permissão para ver processos',
    reasons: {
        responsible: 'Responsável',
        member: 'Equipe',
        sees_all: 'O perfil vê todos os processos',
        emergency: 'Acesso emergencial',
    } as Record<string, string>,
    until: (when: string) => `até ${when}`,
    formLegend: 'Quem pode ver',
    team: 'Equipe do processo',
    teamHint:
        'Você e o responsável entram sozinhos. Depois, a equipe muda na página do processo, em “Portal e sigilo”.',
    noTeam: 'Não há outra pessoa no escritório que possa ver processos.',
};

export const sameNumberText = {
    known: 'Já existe um processo com este número:',
    unconfirmed: 'Corrija o número ou confirme abaixo que é outro processo.',
    confirm: 'É outro processo com o mesmo número (recurso, incidente ou apenso)',
};

export const closingDateText = {
    label: 'Data de encerramento',
    hint: 'Nesta data começam os 5 anos de guarda dos dados do processo. Você pode mudar o dia.',
    missing: 'Sem esta data, os 5 anos de guarda dos dados não começam a contar.',
    notice: (count: number) =>
        count === 1
            ? '1 processo encerrado está sem data de encerramento.'
            : `${count} processos encerrados estão sem data de encerramento.`,
    noticeHint: 'Sem a data, o prazo de guarda dos dados não começa.',
    noticeAction: 'Informar datas',
    pageTitle: 'Processos sem data de encerramento',
    pageHint:
        'O prazo de 5 anos de guarda dos dados começa na data de encerramento. A data sugerida é o dia em que alguém encerrou ou arquivou o processo aqui. Confira antes de salvar.',
    back: '‹ Voltar aos processos',
    column: { case: 'Processo', client: 'Cliente', status: 'Situação', date: 'Encerrado em' },
    dateFor: (title: string) => `Data de encerramento de ${title}`,
    save: 'Salvar',
    saveFor: (title: string) => `Salvar a data de ${title}`,
    none: 'Todos os processos encerrados têm data.',
    noneHint: 'Não há nada para corrigir aqui.',
    oldTitle: 'Esta data tem mais de 5 anos',
    oldHint:
        'O prazo de guarda já terminou. Na próxima madrugada, o sistema elimina de vez os textos de publicações, documentos e registros deste processo que não têm outra obrigação de guarda.',
    oldConfirm: 'Salvar e eliminar',
};
