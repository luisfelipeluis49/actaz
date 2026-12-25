import type { WorkflowStatus } from '../../../i18n/deadlineWorkflow';
import type { Calculation } from '../calculation';

export interface DeadlineDetail {
    id: number;
    title: string;
    kind: string;
    substantive_nature: 'judicial' | 'extrajudicial' | null;
    legal_case_id: number;
    case_title: string;
    case_number: string | null;
    assignee_id: number | null;
    assignee_name: string | null;
    /** Nobody answers for it, or a person who can no longer do the work (#519). */
    needs_assignee: boolean;
    soft_offset_days: number;
    soft_deadline: string;
    fatal_deadline: string;
    workflow_status: WorkflowStatus;
    /** Set when a lawyer cancelled the deadline (#91, #519); it is then closed. */
    cancelled_on: string | null;
    calculation: Calculation | null;
    /** Changes with the dates and the facts; the forms send the one they were opened on. */
    revision: string;
}

export interface ProofRow {
    id: number;
    protocol_number: string;
    filed_at: string;
    size: number;
    mime: string;
    sha256: string;
    review_status: 'approved' | 'returned' | null;
    reviewed_at: string | null;
    return_reason: string | null;
    uploaded_by_name: string | null;
    reviewed_by_name: string | null;
    download_url: string;
    after_fatal_deadline: boolean;
}

/** An open question about the date (#519). */
export interface PendingDecision {
    kind: 'publication_cancelled' | 'publication_changed' | 'calendar_proposal' | 'portal_date';
    /** The fatal date the deadline would have, when it is known already. */
    fatal_deadline: string | null;
    /** Where the decision is taken. */
    href: string | null;
}

/** What this person may do at this step; the server decides, and checks again on each action. */
export interface Abilities {
    assign: boolean;
    start: boolean;
    file: boolean;
    check: boolean;
    /** Correct it, set its date by hand, or cancel it. */
    change: boolean;
    is_filer: boolean;
}

export const deadlinePath = (id: number) => `/erp/juridico/prazos/${id}`;
