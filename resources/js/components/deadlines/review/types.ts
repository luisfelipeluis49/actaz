import type { Calculation } from '../CalculationTrail';

/** Props of the publication review page (#91, #107). */

export interface ReviewView {
    id: number;
    kind: 'cancelled' | 'changed';
    status: 'pending' | 'kept' | 'recalculated' | 'cancelled';
    fatal_deadline_before: string;
    fatal_deadline_after: string | null;
    trigger_date_after: string | null;
    decision_reason: string | null;
    decided_by_name: string | null;
    decided_at: string | null;
    flagged_at: string;
}

export interface DeadlineView {
    id: number;
    title: string;
    kind: string;
    trigger_kind: string | null;
    trigger_date: string | null;
    length: number | null;
    unit: string | null;
    soft_deadline: string;
    fatal_deadline: string;
    assignee_name: string | null;
    is_open: boolean;
    completed: boolean;
    cancelled: boolean;
    can_recalculate: boolean;
    /** Its date was informed by hand; a recalculation replaces it. */
    set_by_hand: boolean;
    /** Filed: the review waits for the double check. */
    awaits_check: boolean;
    court_ref: string | null;
    calculation: Calculation | null;
    /** Changes with the dates and the facts; the decision sends the one the page was opened on. */
    revision: string;
}

export interface PublicationSummary {
    id: number;
    tribunal: string;
    availability_date: string;
    publication_date: string | null;
    cancelled: boolean;
    cancelled_on: string | null;
    cancellation_reason: string | null;
}

/** #107 (G5): the date counted from a correction, shown for the lawyer to choose. */
export interface CorrectionView {
    trigger_date: string;
    from_new_availability: boolean;
    fatal_deadline: string | null;
    calculation: Calculation | null;
    error: string | null;
}

export interface TaskSummary {
    id: number;
    title: string;
    status: string;
    due_on: string | null;
}

export const STATUS_LABEL: Record<ReviewView['status'], string> = {
    pending: 'Pendente de decisão',
    kept: 'Prazo mantido',
    recalculated: 'Prazo recalculado',
    cancelled: 'Prazo cancelado',
};

export const TRIGGER_LABEL: Record<string, string> = {
    availability: 'Disponibilização no Diário',
    publication: 'Publicação',
    intimation: 'Intimação',
    tacit_electronic: 'Envio da intimação eletrônica',
    electronic_citation_confirmed: 'Confirmação da citação eletrônica',
    manual: 'Dia do começo informado',
};

export const UNIT_LABEL: Record<string, string> = {
    business_days: 'dias úteis',
    days: 'dias corridos',
    months: 'meses',
    years: 'anos',
};

export const TASK_STATUS_LABEL: Record<string, string> = {
    todo: 'A fazer',
    in_progress: 'Em andamento',
    done: 'Concluída',
};
