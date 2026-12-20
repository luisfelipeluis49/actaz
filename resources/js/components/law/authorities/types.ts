/** Props shapes sent by `src/http/handlers/law/legal_authorities.rs` (#215). */

export interface AuthorityProvenanceFields {
    court: string;
    kind: string;
    kind_label: string;
    identifier: string;
    title: string;
    enunciado: string;
    source_url: string;
    edition: string;
    published_on: string;
    validity_status: string;
    validity_status_label: string;
    validity_checked_at: string | null;
    retrieved_at: string;
    text_sha256: string;
    validity_warning: string | null;
}

export interface AuthorityListItem extends AuthorityProvenanceFields {
    id: number;
    href: string;
}

export interface AuthorityDetail extends AuthorityProvenanceFields {
    id: number;
    created_at: string;
    updated_at: string;
}

export interface AuthorityRevisionItem {
    id: number;
    previous_enunciado: string;
    new_enunciado: string;
    previous_sha256: string;
    new_sha256: string;
    previous_status: string;
    previous_status_label: string;
    new_status: string;
    new_status_label: string;
    change_kind: string;
    change_kind_label: string;
    source_url: string;
    detected_at: string;
}

export interface AuthorityFiltersState {
    q: string;
    court: string | null;
    kind: string | null;
    validity_status: string | null;
}

export interface FilterOption {
    value: string;
    label: string;
}
