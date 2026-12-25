// pt-BR labels for the publications inbox and OAB registrations (#27). Keys match the codes stored in the database.

export const publicationFilterLabels: Record<string, string> = {
    pending: 'Pendentes',
    new: 'Novas',
    matched: 'Vinculadas',
    unmatched: 'Sem processo',
    dismissed: 'Descartadas',
    processed: 'Processadas',
    all: 'Todas',
};

export const publicationStatusLabels: Record<string, string> = {
    matched: 'Vinculada',
    unmatched: 'Sem processo',
    dismissed: 'Descartada',
    processed: 'Processada',
};

export const matchReasonLabels: Record<string, string> = {
    cnj_number: 'Número CNJ',
    oab: 'Inscrição OAB',
    manual: 'Vínculo manual',
};

export const mediumLabels: Record<string, string> = {
    D: 'Diário (DJEN)',
    E: 'Edital',
};

export const sourceLabels: Record<string, string> = {
    djen: 'DJEN — Diário de Justiça Eletrônico Nacional',
    fake: 'Fonte de teste',
};

export const oabKindLabels: Record<string, string> = {
    principal: 'Principal',
    supplementary: 'Suplementar',
};

export function labelFor(labels: Record<string, string>, code: string | null | undefined): string {
    if (!code) {
        return '—';
    }
    return labels[code] ?? code;
}

export const courtUnitStrings = {
    label: 'Comarca ou unidade',
    none: 'Não informar',
    hint: 'Os feriados municipais e as suspensões da comarca ou unidade escolhida entram no cálculo.',
    fromOrgan: (organ: string) =>
        `Preenchida a partir do órgão da publicação (“${organ}”). Confira e troque se for outra.`,
    fromCase: 'É a comarca do processo. Confira e troque se o prazo corre em outro lugar.',
    remember: 'Usar também nos próximos prazos deste processo',
    rememberHint: 'Sem marcar, vale só para este prazo.',
    saved: 'Unidade registrada no prazo',
};
