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
    soft_deadline: string;
    fatal_deadline: string;
    workflow_status: WorkflowStatus;
    /** #91: set when a lawyer cancelled the deadline after a publication review; it is then closed. */
    cancelled_on: string | null;
    calculation: Calculation | null;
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

/** What this person may do at this step; the server decides, and checks again on each action. */
export interface Abilities {
    assign: boolean;
    start: boolean;
    file: boolean;
    check: boolean;
    is_filer: boolean;
}

export const deadlinePath = (id: number) => `/erp/juridico/prazos/${id}`;
