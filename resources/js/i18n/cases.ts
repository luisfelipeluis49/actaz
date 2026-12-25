// pt-BR labels for the case registry (#23). Values match the codes stored in `legal_cases`.

export const caseTypeLabels: Record<string, string> = {
    judicial: 'Judicial',
    extrajudicial: 'Extrajudicial',
};

export const caseStatusLabels: Record<string, string> = {
    active: 'Ativo',
    suspended: 'Suspenso',
    closed: 'Encerrado',
    archived: 'Arquivado',
};

export const caseInstanceLabels: Record<string, string> = {
    first: '1ª instância',
    second: '2ª instância',
    superior: 'Tribunais superiores',
};

export const casePhaseLabels: Record<string, string> = {
    knowledge: 'Conhecimento',
    appeal: 'Recursal',
    enforcement: 'Execução / cumprimento de sentença',
    closed: 'Encerrado',
};

/** The client's side in the case (#198): codes match `CLIENT_POLOS` on the server. */
export const clientPoloLabels: Record<string, string> = {
    ativo: 'Polo ativo (autor / requerente)',
    passivo: 'Polo passivo (réu / requerido)',
    terceiro: 'Terceiro interessado',
};

/** Compact polo labels for badges and pickers. */
export const clientPoloShortLabels: Record<string, string> = {
    ativo: 'Polo ativo',
    passivo: 'Polo passivo',
    terceiro: 'Terceiro',
};

/** Select options for the polos the server allows, in its order. */
export const clientPoloOptions = (polos: readonly string[], labels = clientPoloLabels) =>
    polos.map((value) => ({ value, label: labels[value] ?? value }));

export const deadlineKindLabels: Record<string, string> = {
    procedural: 'Processual',
    criminal: 'Processual penal',
    substantive: 'Material',
};

export const taskStatusLabels: Record<string, string> = {
    todo: 'A fazer',
    in_progress: 'Em andamento',
    done: 'Concluída',
};

/** The conflict check of a case (#519). A case that nobody checked is not a case without a conflict. */
export const caseConflictText = {
    title: 'Conflitos de interesses',
    check: 'Verificar conflitos',
    details: 'Ver detalhes',
    unchecked: 'Conflitos ainda não verificados.',
    nothingToCompare: 'Informe o cliente ou a parte contrária para verificar conflitos.',
    clear: 'Nenhum possível conflito na última verificação.',
    partial: 'Nenhum conflito em aberto no que foi comparado, mas algo ficou de fora. Verifique para ver o motivo.',
    released: 'Possíveis conflitos liberados com justificativa.',
    possible: 'Possível conflito de interesses',
    possibleHelp: 'O cliente ou a parte contrária deste processo coincide com outro registro do escritório.',
    incomplete: 'Verificação de conflitos não concluída',
    incompleteHelp: 'Ainda não se sabe se há conflito. Verifique novamente.',
    merged: 'Verifique os conflitos novamente',
    mergedHelp: 'O cliente deste processo foi unido a outro contato. A verificação anterior não vale mais.',
} as const;

export const activityLabels: Record<string, string> = {
    'legal_case.created': 'Caso cadastrado',
    'legal_case.updated': 'Caso atualizado',
    'legal_case.calendar_chosen': 'Comarca do calendário de prazos alterada',
    'legal_case.status_changed': 'Situação alterada',
    // #519
    'legal_case.handed_over': 'Trabalho transferido na saída de um membro',
    'legal_case.sealed': 'Processo colocado em segredo de justiça',
    'legal_case.unsealed': 'Segredo de justiça retirado',
    'legal_case.member_added': 'Pessoa incluída entre as que podem ver o processo',
    'legal_case.member_removed': 'Pessoa retirada das que podem ver o processo',
    'legal_case.responsible_changed': 'Responsável alterado',
    'legal_case.strict_seal_enabled': 'Sigilo estrito ativado',
    'legal_case.strict_seal_disabled': 'Sigilo estrito desativado',
    // #105
    'legal_case.secrecy_lifted': 'Levantamento do sigilo registrado',
    'legal_case.released': 'Processo liberado para todo o escritório',
    'lgpd.erasure_refused': 'Pedido de eliminação (LGPD) recusado',
    'lgpd.erasure_fulfilled': 'Pedido de eliminação (LGPD) atendido',
    // #106
    'legal_case.stall_periods_updated': 'Prazos legais de paralisação atualizados',
    // #71
    'legal_case.outcome_updated': 'Desfecho do processo atualizado',
    // #519
    'legal_case.conflict_checked': 'Conflitos de interesses verificados',
    'legal_case.conflict_cleared': 'Possíveis conflitos liberados com justificativa',
    'legal_case.conflict_reset': 'Verificação de conflitos anulada: cliente unido a outro contato',
    // #74
    'legal_case.confidentiality_changed': 'Nível de confidencialidade alterado',
    // #204
    'process_monitor.sealed_opt_in_granted': 'Monitoramento externo autorizado',
    'process_monitor.sealed_opt_in_revoked': 'Autorização de monitoramento externo revogada',
    // #519
    'document_requirement.created': 'Documento solicitado ao cliente',
    'document_requirement.validated': 'Documento do cliente validado',
    'document_requirement.rejected': 'Documento do cliente recusado',
};

/** The history line of a code; one the screen does not know yet is never shown raw. */
export const activityLabel = (code: string) => activityLabels[code] ?? 'Outro registro do sistema';

/** Where a sealed case was seen: the constants of `models::sealed_case_view` and the names the handlers pass. */
export const sealedViewLabels: Record<string, string> = {
    dossier: 'Página do processo',
    case_edit: 'Edição do processo',
    deadline: 'Prazo',
    filing_proof: 'Comprovante de protocolo',
    publication: 'Publicação',
    publication_review: 'Revisão de publicação',
    domicilio_communication: 'Domicílio Eletrônico',
    crm_conflicts: 'Verificação de conflitos',
    timesheet: 'Horas',
    vault_document: 'Documento do cofre',
    search: 'Título de documento na busca',
    case_expense_receipt: 'Comprovante de despesa',
    invoice_queue: 'Fila de faturamento',
    invoice_draft_item: 'Item de fatura',
    invoice_client_view: 'Fatura do cliente',
    finance_title: 'Contas a pagar e receber',
    finance_entry: 'Lançamento financeiro',
    finance_entry_link: 'Lançamento financeiro',
    finance_charge: 'Cobrança',
    finance_books_client_fund_subledger: 'Livro de valores de clientes',
    client_fund_case_option: 'Valores de clientes',
    client_fund_fee_title: 'Honorários em valores de clientes',
    client_fund_authorization: 'Autorização em valores de clientes',
    client_fund_receipt: 'Recebimento de valores de clientes',
    client_fund_receipt_reversal: 'Estorno em valores de clientes',
    client_fund_statement: 'Prestação de contas ao cliente',
    client_fund_statement_csv: 'Prestação de contas em planilha',
    client_fund_statement_reversal: 'Estorno de prestação de contas',
};

export const caseFieldLabels: Record<string, string> = {
    case_type: 'Tipo',
    title: 'Título',
    status: 'Situação',
    case_number: 'Número CNJ',
    court: 'Tribunal',
    court_unit: 'Vara / órgão julgador',
    district: 'Comarca / foro',
    state: 'UF',
    instance: 'Instância',
    phase: 'Fase',
    practice_area: 'Área de atuação',
    client_polo: 'Polo do cliente',
    subject: 'Assunto',
    opposing_party: 'Parte contrária',
    cause_value_cents: 'Valor da causa',
    opened_on: 'Data de abertura',
    closed_on: 'Data de encerramento',
    description: 'Descrição',
    contact_id: 'Cliente',
    responsible_user_id: 'Responsável',
};

export const brazilianStates = [
    'AC',
    'AL',
    'AP',
    'AM',
    'BA',
    'CE',
    'DF',
    'ES',
    'GO',
    'MA',
    'MT',
    'MS',
    'MG',
    'PA',
    'PB',
    'PR',
    'PE',
    'PI',
    'RJ',
    'RN',
    'RS',
    'RO',
    'RR',
    'SC',
    'SP',
    'SE',
    'TO',
];

export function labelFor(labels: Record<string, string>, value: string | null | undefined): string {
    if (!value) {
        return '—';
    }
    return labels[value] ?? value;
}

/** Formats a date-only ISO string (`2024-03-15`) as dd/MM/yyyy without shifting it across time zones. */
export function formatIsoDateBR(isoDate: string | null | undefined): string {
    if (!isoDate) {
        return '—';
    }
    const match = /^(\d{4})-(\d{2})-(\d{2})/.exec(isoDate);
    return match ? `${match[3]}/${match[2]}/${match[1]}` : isoDate;
}

const SAO_PAULO_DAY = new Intl.DateTimeFormat('en-CA', { timeZone: 'America/Sao_Paulo' });
const DAY_MS = 86_400_000;
/** Older than this, a date says more than a number of days. */
const RECENT_DAYS = 30;

/** The calendar day of a moment in São Paulo, as `yyyy-MM-dd`, to compare with date-only values. */
export function dayInSaoPaulo(moment: Date = new Date()): string {
    return SAO_PAULO_DAY.format(moment);
}

/** Calendar days from one `yyyy-MM-dd` to another; negative when `to` comes first. */
export function daysBetween(from: string, to: string): number {
    return Math.round((Date.parse(to.slice(0, 10)) - Date.parse(from.slice(0, 10))) / DAY_MS);
}

/** "hoje", "ontem", "há 3 dias"; older than a month, the date itself. */
export function daysAgoBR(timestamp: string, now: Date = new Date()): string {
    const moment = new Date(timestamp);
    if (Number.isNaN(moment.getTime())) return timestamp;
    const day = dayInSaoPaulo(moment);
    const days = daysBetween(day, dayInSaoPaulo(now));
    if (days <= 0) return 'hoje';
    if (days === 1) return 'ontem';
    return days <= RECENT_DAYS ? `há ${days} dias` : formatIsoDateBR(day);
}

/** Under a column named "Área" the word "Direito" says nothing: "Direito do Consumidor" → "Consumidor". */
export function shortAreaName(name: string): string {
    return name.replace(/^Direito (?:d[aeo]s? )?/, '');
}

/** Formats a UTC timestamp as dd/MM/yyyy HH:mm in America/Sao_Paulo. */
export function formatTimestampBR(timestamp: string): string {
    const date = new Date(timestamp);
    if (Number.isNaN(date.getTime())) {
        return timestamp;
    }
    return new Intl.DateTimeFormat('pt-BR', {
        timeZone: 'America/Sao_Paulo',
        day: '2-digit',
        month: '2-digit',
        year: 'numeric',
        hour: '2-digit',
        minute: '2-digit',
    }).format(date);
}
