/** Texts of "Fechamento do mês" (#519). */

export const CLOSING_PAGE = '/erp/financeiro/fechamento';

/** `2027-06` is "junho de 2027". */
export function monthName(month: string): string {
    const [year, number] = month.split('-').map(Number);
    return new Date(Date.UTC(year ?? 0, (number ?? 1) - 1, 1)).toLocaleDateString('pt-BR', {
        month: 'long',
        year: 'numeric',
        timeZone: 'UTC',
    });
}

const capital = (text: string) => text.charAt(0).toUpperCase() + text.slice(1);

const plural = (count: number, one: string, many: string) => `${count} ${count === 1 ? one : many}`;

export const closingText = {
    title: 'Fechamento do mês',
    intro: 'Feche o mês depois de conferir. Um mês fechado não muda mais, e uma correção entra no mês aberto.',
    months: 'Meses encerrados',
    otherMonth: 'Outro mês',
    show: 'Ver',
    open: 'Aberto',
    closed: 'Fechado',
    result: { caixa: 'Resultado pelo regime de caixa', competencia: 'Resultado pelo regime de competência' } as Record<
        string,
        string
    >,
    income: 'Receitas',
    payers: {
        PF: 'Recebido de pessoas físicas',
        PJ: 'Recebido de empresas',
        'Não classificado': 'Recebido de quem não tem CPF ou CNPJ no cadastro',
    } as Record<string, string>,
    expense: 'Despesas',
    net: 'Resultado',
    estimate: 'Estimativa de impostos',
    notCalculated: 'O ActaZ não calcula este mês',
    seeTaxes: 'Ver a estimativa',
    disclaimer: 'A estimativa não é uma declaração. Confirme com seu contador.',
    beforeTitle: 'Antes de fechar',
    pendingLines: (count: number) =>
        `${plural(count, 'linha do extrato ainda não foi conciliada', 'linhas do extrato ainda não foram conciliadas')}.`,
    drafts: (count: number) =>
        `${plural(count, 'rascunho de fatura', 'rascunhos de fatura')} deste mês ainda não ${count === 1 ? 'foi emitido' : 'foram emitidos'}. Com o mês fechado, não será possível emitir.`,
    earlierOpen: (months: string[]) =>
        `${months.length === 1 ? 'Um mês anterior com movimento continua aberto' : `${months.length} meses anteriores com movimento continuam abertos`} (o mais recente é ${monthName(months[0] ?? '')}). Uma mudança neles ainda altera o saldo inicial, a receita de 12 meses do Simples e o limite do trimestre, e a estimativa guardada aqui pode ficar desatualizada.`,
    allClear: 'Nenhuma pendência encontrada neste mês.',
    whatCloses:
        'Ao fechar, ninguém altera mais lançamentos, baixas, faturas e títulos deste mês, e o resultado e a estimativa de impostos ficam guardados como estão.',
    close: 'Fechar mês',
    closeTitle: (month: string) => `Fechar ${monthName(month)}?`,
    closeBody:
        'O mês fica somente para leitura para todos. Só um administrador pode reabrir, com um motivo que fica registrado.',
    cannotClose:
        'Para fechar o mês, é preciso poder gerir o financeiro e, quando o escritório tem impostos, também os impostos.',
    isClosed: (month: string) => `${capital(monthName(month))} está fechado.`,
    lateCorrection:
        'A página mostra os valores guardados no fechamento. Para corrigir algo deste mês, registre o lançamento em um mês aberto e informe em “Corrige um mês fechado” que ele se refere a este.',
    reopen: 'Reabrir mês',
    reopenTitle: (month: string) => `Reabrir ${monthName(month)}`,
    reopenBody:
        'Todos com acesso ao financeiro poderão alterar o mês de novo. Os meses seguintes que já estão fechados mantêm a estimativa guardada.',
    reason: 'Motivo da reabertura',
    reasonHint: 'Fica no histórico. Não escreva dados pessoais.',
    onlyAdministrator: 'Só um administrador do escritório pode reabrir o mês.',
    history: 'Histórico',
    noHistory: 'Nenhum mês foi fechado ainda.',
    closedLine: (by: string | null, at: string) => `Fechado por ${by ?? 'pessoa removida'} em ${at}`,
    reopenedLine: (by: string | null, at: string) => `Reaberto por ${by ?? 'pessoa removida'} em ${at}`,
    correctsMonth: 'Corrige um mês fechado',
    correctsNone: 'Não',
    correctsHint: 'O lançamento conta no mês aberto e fica ligado ao mês que ele corrige.',
    correctsNote: (month: string) => `Corrige ${monthName(month)}`,
    taxNotice: 'Este mês está fechado. Estes são os valores guardados no fechamento.',
    taxNoticeNone:
        'Este mês está fechado, e não havia estimativa de impostos para o escritório quando ele foi fechado. Um regime escolhido depois não muda um mês fechado.',
    taxNoticePlain: 'Este mês está fechado.',
    goToClosing: 'Ver o fechamento',
    confirmedByClosing: 'O mês está fechado: a estimativa não muda e não precisa de nova conferência.',
    cancelNoteOfClosedMonth: (month: string) =>
        `${capital(monthName(month))} está fechado. A nota pode ser cancelada, mas a fatura só pode ser cancelada depois que um administrador reabrir o mês.`,
};
