/** Props of Jurídico > Vencimentos (obligations with due dates). */

export interface ObligationRow {
    id: number;
    kind: string;
    kind_label: string;
    title: string;
    notes: string | null;
    legal_case_id: number | null;
    vault_document_id: number | null;
    due_on: string;
    occurrence_index: number;
    recurrence_kind: string;
    lead_days: number[];
    responsible_user_id: number | null;
    status: string;
    snoozed_until: string | null;
    snooze_count: number;
    revision: number;
    days_until: number;
    group: 'overdue' | 'week' | 'thirty' | 'later' | 'closed';
    case_label: string | null;
    responsible_name: string | null;
    can_act: boolean;
    can_reassign: boolean;
}

export interface ObligationFilters {
    kind: string | null;
    responsible: string | null;
    case: string | null;
    status: string | null;
}

export type Member = { id: number; name: string };
export type KindOption = { value: string; label: string };
export type CaseOption = { id: number; label: string };
