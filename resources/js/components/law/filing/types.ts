/** Props contract of the assisted court-filing screens (#212, ADR 0079). Mirrors `filing_packages/read.rs`. */

export type FilingStatus =
    | 'draft'
    | 'ready_for_confirmation'
    | 'confirmed'
    | 'submitting'
    | 'filed'
    | 'handoff_required'
    | 'cancelled';

export interface OptionItem {
    value: string;
    label: string;
}

export interface PackageSummaryRow {
    id: number;
    legal_case_id: number;
    case_title: string;
    case_is_sealed: boolean;
    deadline_id: number | null;
    title: string;
    cnj_number: string;
    court_code: string;
    court_system: string;
    court_label: string;
    petition_kind: string;
    petition_kind_label: string;
    status: string;
    status_label: string;
    preflight_passed: boolean;
    double_check_required: boolean;
    double_checked_at: string | null;
    confirmed_at: string | null;
    filed_at: string | null;
    protocol_number: string | null;
    protocol_unconfirmed?: boolean;
    revision: number;
    updated_at: string;
}

export interface CaseCandidate {
    id: number;
    title: string;
    case_number: string | null;
    is_sealed: boolean;
}

export interface PackageFilters {
    status: string | null;
    case_id: number | null;
}

export interface PreflightItem {
    code: string;
    label: string;
    passed: boolean;
    required: boolean;
    detail: string;
}

export interface PreflightReport {
    passed?: boolean;
    court_code?: string;
    court_system?: string;
    court_label?: string;
    max_single_file_bytes?: number;
    max_total_bytes?: number;
    attachment_count?: number;
    total_bytes?: number;
    items?: PreflightItem[];
}

export interface UnresolvedCaseHandoff {
    package_id: number;
    status: string;
    protocol_number: string | null;
    protocol_unconfirmed?: boolean;
}

export interface PackageDetail {
    id: number;
    legal_case_id: number;
    case_title: string;
    case_is_sealed: boolean;
    case_instance?: string | null;
    case_instance_label?: string;
    deadline_id: number | null;
    title: string;
    cnj_number: string;
    court_code: string;
    court_system: string;
    court_label: string;
    petition_kind: string;
    petition_kind_label: string;
    classe_processual: string | null;
    assunto_processual: string | null;
    notes: string | null;
    status: string;
    status_label: string;
    preflight_passed: boolean;
    preflight_report: PreflightReport | null;
    created_by_user_id: number | null;
    created_by_name: string | null;
    confirmed_by_user_id: number | null;
    confirmed_by_name: string | null;
    confirmed_at: string | null;
    confirmation_sha256: string | null;
    double_check_required: boolean;
    double_checked_by_user_id: number | null;
    double_checked_by_name: string | null;
    double_checked_at: string | null;
    filed_by_user_id: number | null;
    filed_by_name: string | null;
    filed_at: string | null;
    protocol_number: string | null;
    secondary_protocol_number?: string | null;
    protocol_unconfirmed?: boolean;
    /** The court's own date and time for `protocol_number`. */
    court_filed_at?: string | null;
    /** Numbers a court gave that are not the number of this package. */
    other_court_numbers?: string[];
    filing_proof_id: number | null;
    receipt_vault_document_id: number | null;
    receipt_download_url: string | null;
    handoff_requires_court_check?: boolean;
    court_checked_by_user_id?: number | null;
    court_checked_by_name?: string | null;
    court_checked_at?: string | null;
    court_check_reason?: string | null;
    case_unresolved_handoff?: UnresolvedCaseHandoff | null;
    revision: number;
    created_at: string;
    updated_at: string;
}

export interface CourtProfile {
    court_code: string;
    court_system: string;
    court_label: string;
    max_single_file_bytes: number;
    max_total_bytes: number;
    accepted_petition_mimes: string[];
    accepted_attachment_mimes: string[];
    guidance: string[];
}

export interface LinkedDeadline {
    id: number;
    title: string;
    fatal_deadline: string;
    soft_deadline: string;
    workflow_status: string;
    workflow_label: string;
    /** The filing will not be recorded on it. */
    cancelled: boolean;
}

export interface AttachmentView {
    id: number;
    vault_document_id: number;
    role: string;
    role_label: string;
    position: number;
    label: string;
    document_sha256: string;
    size_bytes: number;
    mime_type: string;
    created_at: string;
}

export interface AvailableDocument {
    id: number;
    title: string;
    kind: string;
    mime_type: string;
    size_bytes: number;
}

export interface AttemptView {
    id: number;
    filer_channel: string;
    actor_user_id: number | null;
    actor_name: string | null;
    status: string;
    error_code: string | null;
    receipt_sha256: string | null;
    court_numbers?: string[];
    court_filed_at?: string | null;
    created_at: string;
}

export interface DossierPackageSummary {
    id: number;
    title: string;
    petition_kind: string;
    petition_kind_label: string;
    court_code: string;
    court_system: string;
    status: string;
    status_label: string;
    preflight_passed: boolean;
    double_check_required: boolean;
    protocol_number: string | null;
    protocol_unconfirmed?: boolean;
    filed_at: string | null;
    updated_at: string;
}

/** An active credential of the current lawyer, offered on the automated filing panel (#359). */
export interface ActorCredentialOption {
    id: number;
    kind: string;
    provider: string;
    label: string;
    subject_cn: string;
    expires_at: string | null;
}

/** `bot_filing` on the package page: only channels that can actually run for this court, firm and lawyer. */
export interface BotFilingView {
    available_channels: string[];
    cloud_a3_available: boolean;
    actor_credentials: ActorCredentialOption[];
    preferred_channel: string | null;
    unavailable_reason?: string | null;
}
