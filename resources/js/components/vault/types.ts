export interface VersionRow {
    id: number;
    version_number: number;
    mime_type: string;
    size_bytes: number;
    sha256: string;
    uploaded_by: string | null;
    change_note: string | null;
    restored_from_version_id: number | null;
    created_at: string;
}

export interface LifecycleLogRow {
    id: number;
    from_state: string | null;
    to_state: string;
    actor: string | null;
    reason: string | null;
    outside_platform_signed: boolean;
    created_at: string;
}

export interface DocumentRow {
    id: number;
    title: string;
    kind: string | null;
    confidentiality_level: string;
    lifecycle_state: string;
    requires_review: boolean;
    current_version_number: number;
    revision: number;
    allowed_transitions: string[];
    document_origin: string;
    digitized_at: string | null;
    digitized_by_name: string | null;
    digitization_document_type: string | null;
    digitization_process: string | null;
    last_integrity_check_at: string | null;
    last_integrity_status: string | null;
    retention_ends_on: string | null;
    legal_hold: boolean;
    legal_hold_reason: string | null;
    case_id: number | null;
    case_label: string | null;
    contact_id: number | null;
    contact_name: string | null;
    uploaded_by: string | null;
    size_bytes: number | null;
    mime_type: string | null;
    sha256: string | null;
    created_at: string | null;
    can_delete: boolean;
    versions: VersionRow[];
    lifecycle_logs: LifecycleLogRow[];
}

export function xsrfToken() {
    const cookie = document.cookie.split('; ').find((item) => item.startsWith('XSRF-TOKEN='));
    return cookie ? decodeURIComponent(cookie.slice('XSRF-TOKEN='.length)) : '';
}

export function formatDateBR(isoDate: string): string {
    const parts = isoDate.split('-');
    if (parts.length !== 3) return isoDate;
    return `${parts[2]}/${parts[1]}/${parts[0]}`;
}
