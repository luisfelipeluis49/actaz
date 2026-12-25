// pt-BR labels for hearings and expert examinations (#30). Keys match the codes stored in the database.

export const hearingTypeLabels: Record<string, string> = {
    conciliation: 'Conciliação/mediação (Art. 334 CPC)',
    instruction: 'Instrução e julgamento (Arts. 358 e ss. CPC)',
    oral_argument: 'Sustentação oral',
    other: 'Outra',
};

export const hearingModeLabels: Record<string, string> = {
    in_person: 'Presencial',
    virtual: 'Virtual',
    hybrid: 'Híbrida',
};

export const hearingStatusLabels: Record<string, string> = {
    scheduled: 'Designada',
    held: 'Realizada',
    postponed: 'Adiada',
    cancelled: 'Cancelada',
};

export const examinationStatusLabels: Record<string, string> = {
    appointed: 'Perito nomeado',
    scheduled: 'Perícia agendada',
    report_filed: 'Laudo entregue',
    concluded: 'Concluída',
};

export const triggerKindLabels: Record<string, string> = {
    availability: 'Disponibilização no DJe/DJEN',
    publication: 'Publicação',
    intimation: 'Intimação (consulta eletrônica)',
    tacit_electronic: 'Intimação eletrônica tácita (envio + 10 dias)',
    manual: 'Dia do começo informado manualmente',
};

export const doublingLabels: Record<string, string> = {
    '': 'Sem prazo em dobro',
    public_prosecutor: 'Ministério Público (Art. 180 CPC)',
    public_treasury: 'Fazenda Pública (Art. 183 CPC)',
    public_defender: 'Defensoria Pública (Art. 186 CPC)',
    co_parties_distinct_counsel: 'Litisconsortes com procuradores distintos (Art. 229 CPC)',
};

export const hearingStrings = {
    pageTitle: 'Audiências & Perícias',
    hearings: 'Audiências',
    examinations: 'Perícias',
    newHearing: 'Nova audiência',
    newExamination: 'Nova perícia',
    editHearing: 'Editar audiência',
    editExamination: 'Editar perícia',
    noHearings: 'Nenhuma audiência cadastrada.',
    noExaminations: 'Nenhuma perícia cadastrada.',
    noHearingsInPeriod: 'Nenhuma audiência no período.',
    noExaminationsInPeriod: 'Nenhuma perícia no período.',
    confirmDeleteHearing: 'Excluir esta audiência?',
    confirmDeleteExamination: 'Excluir esta perícia?',
    timezoneHint: 'Horário de Brasília (America/Sao_Paulo).',
    fields: {
        case: 'Processo',
        hearingType: 'Tipo',
        startsAt: 'Início',
        endsAt: 'Término (opcional)',
        mode: 'Modalidade',
        location: 'Local',
        link: 'Link da sala virtual',
        modeHint: 'Presencial exige local; virtual exige link; híbrida exige local, link ou ambos.',
        status: 'Situação',
        responsible: 'Advogado responsável',
        outcomeNotes: 'Resultado / observações',
        expertName: 'Perito',
        specialty: 'Especialidade',
        appointmentOrderDate: 'Data do despacho de nomeação',
        examinationAt: 'Data e hora da perícia',
        examinationPlace: 'Local da perícia',
        reportDueOn: 'Prazo para entrega do laudo',
        reportDueHint: 'Data fixada pelo juiz (Art. 465, caput, CPC). Não é calculada pelo sistema.',
        assistantExpert: 'Assistente técnico',
        fee: 'Honorários periciais (R$)',
        feeHint: 'Ex.: 1.234,56',
        notes: 'Observações',
    },
    noResponsible: 'Sem responsável',
    selectCase: 'Selecione o processo',
    derived: {
        button: 'Criar prazo',
        title: 'Criar prazo da perícia',
        rule: 'Prazo',
        deadlineTitle: 'Título do prazo',
        triggerKind: 'Marco inicial',
        triggerDate: 'Data do marco inicial',
        triggerHint: (event: string) =>
            `Informe a data da ${event}. Não use a data do despacho nem a da entrega do laudo.`,
        doubled: 'Prazo em dobro',
        courtRef: 'Tribunal (J.TR, opcional)',
        courtHint: 'Em branco: usa o tribunal do número CNJ do processo.',
        assignee: 'Responsável pelo prazo',
        softOffset: 'Antecedência do prazo interno (dias úteis)',
        length: (n: number, article?: string) => `${n} dias úteis (prazo processual${article ? `, ${article}` : ''})`,
        preview: 'Prévia do cálculo',
        previewPending: 'Preencha o marco inicial para ver a prévia.',
        save: 'Criar prazo',
    },
    backward: {
        button: 'Prazos da audiência',
        buttonLabel: (date: string) => `Prazos da audiência de ${date}`,
        title: 'Criar prazo contado para trás da audiência',
        intro: (article?: string) =>
            `O prazo é contado para trás a partir do dia da audiência (excluído), em dias úteis, pulando feriados, dias sem expediente, suspensões e o recesso ${article ? `do ${article}` : 'de 20/12 a 20/01'}. A data nunca é adiada.`,
        rule: 'Prazo',
        actor: (actor: string) => `Quem deve agir: ${actor}`,
        length: (n: number) => `${n} dias úteis antes da audiência`,
        deadlineTitle: 'Título do prazo',
        courtRef: 'Tribunal (J.TR, opcional)',
        courtHint: 'Em branco: usa o tribunal do número CNJ do processo.',
        assignee: 'Responsável pelo prazo',
        softOffset: 'Antecedência do prazo interno (dias úteis)',
        preview: 'Prévia do cálculo',
        previewPending: 'Calculando a prévia…',
        noRules: 'Não há prazos contados para trás para este tipo de audiência.',
        save: 'Criar prazo',
    },
    filters: {
        legend: 'Filtros',
        kind: 'Tipo',
        all: 'Audiências e perícias',
        hearing: 'Somente audiências',
        examination: 'Somente perícias',
        status: 'Situação',
        anyStatus: 'Todas',
        responsible: 'Responsável',
        anyone: 'Todos',
        case: 'Processo',
        anyCase: 'Todos os processos',
        from: 'De',
        to: 'Até',
        apply: 'Aplicar filtros',
        clear: 'Limpar',
    },
    columns: {
        date: 'Data',
        type: 'Tipo',
        case: 'Processo',
        place: 'Local / link',
        status: 'Situação',
        responsible: 'Responsável',
        expert: 'Perito',
        examination: 'Perícia',
        reportDue: 'Laudo até',
        fee: 'Honorários',
        actions: 'Ações',
    },
    noDate: 'Sem data definida',
};

export function labelOf(labels: Record<string, string>, value: string | null | undefined): string {
    if (!value) {
        return '—';
    }
    return labels[value] ?? value;
}

/** Cents as the pt-BR amount typed in the form (`123456` → `1.234,56`). */
export function centsToInput(cents: number | null): string {
    if (cents === null) {
        return '';
    }
    return new Intl.NumberFormat('pt-BR', {
        minimumFractionDigits: 2,
        maximumFractionDigits: 2,
    }).format(cents / 100);
}
