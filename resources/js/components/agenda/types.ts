export type Area = 'crm' | 'law' | 'adm';
export type TaskStatus = 'todo' | 'in_progress' | 'done';
export type TaskPriority = 'low' | 'normal' | 'high';
export type AgendaView = 'board' | 'week' | 'list';

export interface TaskCard {
    id: number;
    title: string;
    description: string | null;
    area: Area;
    status: TaskStatus;
    priority: TaskPriority;
    due_on: string | null;
    assignee_id: number | null;
    assignee_name: string | null;
    legal_case_id: number | null;
    case_title: string | null;
    completed_at: string | null;
}

interface AgendaItemBase {
    id: number;
    title: string;
    /** Local (America/Sao_Paulo) day, `YYYY-MM-DD`. */
    date: string;
    legal_case_id: number | null;
    case_title: string | null;
    responsible_user_id: number | null;
    responsible_name: string | null;
}

export interface AppointmentItem extends AgendaItemBase {
    kind: 'appointment';
    area: Area;
    end_date: string;
    start_time: string;
    end_time: string;
    starts_local: string;
    ends_local: string;
    starts_at: string;
    ends_at: string;
    all_day: boolean;
    location: string | null;
    notes: string | null;
}

export interface TaskDueItem extends AgendaItemBase {
    kind: 'task';
    area: Area;
    status: TaskStatus;
    priority: TaskPriority;
}

export interface DeadlineItem extends AgendaItemBase {
    kind: 'deadline';
    area: 'law';
    legal_case_id: number;
    deadline_date: 'soft' | 'fatal';
    deadline_kind: string;
    /** Pending review: the source publication was cancelled or changed (#91). */
    publication_review_id: number | null;
}

/** A hearing of a case (#30); cancelled hearings are not sent. */
export interface HearingItem extends AgendaItemBase {
    kind: 'hearing';
    area: 'law';
    legal_case_id: number;
    start_time: string;
    end_time: string | null;
    hearing_type: string;
    mode: string;
    status: string;
    location: string | null;
    link: string | null;
}

/** The examination date or the court-set report due date of an open expert examination (#30). */
export interface ExpertExaminationItem extends AgendaItemBase {
    kind: 'expert_examination';
    area: 'law';
    legal_case_id: number;
    examination_event: 'examination' | 'report_due';
    time: string | null;
    place: string | null;
    status: string;
}

/**
 * Everything with a date on the shared agenda. New kinds (e.g. hearings, #30) add a member here
 * and a branch in `AgendaItemCard`; see docs/domain/agenda.md.
 */
export type AgendaItem = AppointmentItem | TaskDueItem | DeadlineItem | HearingItem | ExpertExaminationItem;

export interface MemberOption {
    id: number;
    name: string;
}

export interface CaseOption {
    id: number;
    title: string;
    case_number: string | null;
    status: string;
}

export interface AgendaFilters {
    area: Area | 'all';
    view: AgendaView;
    assignee: string | null;
    from: string | null;
    to: string | null;
    legal_case_id: number | null;
    week: string | null;
}
