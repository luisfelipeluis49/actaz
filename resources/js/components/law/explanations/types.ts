// Props built by `law::case_act_explanations::dossier_section` (#220, ADR 0082).

export type CaseActExplanationStatus = 'draft' | 'approved' | 'sent' | 'rejected';
export type CaseActSourceKind = 'publication' | 'process_movement';
export type CaseActKind =
    | 'citacao'
    | 'audiencia'
    | 'sentenca'
    | 'transito'
    | 'despacho'
    | 'decisao'
    | 'publicacao'
    | 'movimentacao';

export interface CaseActExplanationView {
    id: number;
    source_kind: CaseActSourceKind;
    source_id: number;
    act_kind: CaseActKind;
    act_kind_label: string;
    /** Civil date `YYYY-MM-DD`. */
    act_date: string | null;
    draft_text: string;
    approved_text: string | null;
    /** No key opens the text of this item: what is here says so, and the review form starts empty. */
    text_unreadable?: boolean;
    status: CaseActExplanationStatus;
    status_label: string;
    used_fallback: boolean;
    guard_rejected_tokens: string[];
    model_name: string | null;
    portal_visible: boolean;
    whatsapp_sent_at: string | null;
    whatsapp_channel_mode: 'session_24h' | 'utility_template' | null;
    approved_at: string | null;
    rejected_at: string | null;
    revision: number;
    /** The text of a `confidencial` case reaches the client in the portal only. */
    can_send_whatsapp: boolean;
}

export interface ExplainableActView {
    source_kind: CaseActSourceKind;
    source_id: number;
    act_date: string | null;
    preview: string;
}

/** Built by `portal::cases::portal_explanations`: approved text only, never drafts or guard details. */
export interface PortalCaseActExplanationView {
    id: number;
    source_kind: CaseActSourceKind;
    act_kind: CaseActKind;
    act_kind_label: string;
    act_date: string | null;
    explanation: string;
    approved_at: string | null;
}

/** `sent` and `rejected` are final in `workflow::ensure_mutable_revision`; drafts and approvals stay editable. */
export function isEditableExplanation(explanation: Pick<CaseActExplanationView, 'status'>): boolean {
    return explanation.status === 'draft' || explanation.status === 'approved';
}
