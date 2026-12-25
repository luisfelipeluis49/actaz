/** The history of a deadline's dates (`deadline_changes`, ADR 0097). Keys match `DeadlineChangeKind`. */
export interface ChangeRow {
    id: number;
    kind: string;
    changed_at: string;
    /** `null` when the system made the change. */
    changed_by_name: string | null;
    reason: string | null;
    previous_fatal_deadline: string;
    fatal_deadline: string;
    previous_soft_deadline: string;
    soft_deadline: string;
}

/** A ground for setting the date by hand. */
export interface HandBasisOption {
    value: string;
    label: string;
    legal_basis: string;
}

const KINDS: Record<string, string> = {
    corrected: 'Prazo corrigido',
    date_set: 'Data informada manualmente',
    cancelled: 'Prazo cancelado',
    calendar_accepted: 'Recalculado com o novo calendário forense',
    publication_recalculated: 'Recalculado após a revisão da publicação',
    publication_cancelled: 'Cancelado após a revisão da publicação',
    portal_added: 'Intimação pelo portal considerada',
};

export const changeLabel = (kind: string) => KINDS[kind] ?? 'Prazo alterado';
