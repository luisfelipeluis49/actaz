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
    substantive: 'Material',
};

export const taskStatusLabels: Record<string, string> = {
    todo: 'A fazer',
    in_progress: 'Em andamento',
    done: 'Concluída',
};

export const activityLabels: Record<string, string> = {
    'legal_case.created': 'Caso cadastrado',
    'legal_case.updated': 'Caso atualizado',
    'legal_case.status_changed': 'Situação alterada',
    'legal_case.sealed': 'Processo colocado em segredo de justiça',
    'legal_case.unsealed': 'Segredo de justiça retirado',
    'legal_case.member_added': 'Acesso ao processo sigiloso concedido',
    'legal_case.member_removed': 'Acesso ao processo sigiloso removido',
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
