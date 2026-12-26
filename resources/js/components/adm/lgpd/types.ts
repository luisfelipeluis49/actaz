/** Props of Erp/Adm/LgpdRequestShow (one data-subject request, LGPD art. 18). */

export interface DeletionCategoryItem {
    category: string;
    label: string;
    action: string;
    action_label: string;
    legal_basis: string | null;
    retained_until: string | null;
    count: number;
}

export interface DeletionPreview {
    can_erase_completely: boolean;
    requires_partial_anonymization: boolean;
    categories: DeletionCategoryItem[];
}

export interface EventView {
    id: number;
    actor_user_id: number | null;
    actor_kind: string;
    event_type: string;
    from_status: string | null;
    to_status: string | null;
    summary: string | null;
    created_at: number;
}

export interface LgpdRequestDetail {
    id: number;
    contact_id: number | null;
    request_type: string;
    channel: string;
    received_on: string;
    due_on: string;
    simplified_replied_at: number | null;
    status: string;
    is_overdue: boolean;
    identity_verified_at: number | null;
    identity_verification_method: string | null;
    decision_reason: string | null;
    decision_reason_unreadable: boolean;
    response_text: string;
    response_unreadable: boolean;
    /** Whether `response_text` is what the firm saved; otherwise it is a suggestion that follows the choices. */
    response_saved: boolean;
    /** The ready answer for each deletion decision, while the request still waits for one. */
    response_templates: Record<string, string> | null;
    response_sent_at: number | null;
    response_channel: string | null;
    /** The last answer sent while the request waited for its decision. */
    interim_text: string | null;
    interim_sent_at: number | null;
    interim_template: string;
    export_status: string | null;
    export_expires_at: number | null;
    export_error_code: string | null;
    correction_task_id: number | null;
    revision: number;
    can_decide_deletion: boolean;
    /** This person registered the request, and nobody else in the firm may decide it. */
    decides_alone: boolean;
    /** Decided, but the final answer was not sent: the legal term goes on. */
    awaits_answer: boolean;
}

/** Records under restricted access that the data copy leaves out. Sealed records are never counted. */
export interface RestrictedCount {
    kind: string;
    label: string;
    count: number;
}

export type LgpdContact = { id: number; name: string; email: string | null; contact_type: string };
