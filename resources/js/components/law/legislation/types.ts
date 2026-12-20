/** Props mirrored from `src/http/handlers/law/federal_legislation.rs` (#216). */

export interface FilterOption {
    value: string;
    label: string;
}

export interface LegislationFiltersState {
    q: string;
    norm_type: string | null;
    validity_status: string | null;
}

interface NormBase {
    id: number;
    urn: string;
    norm_type: string;
    norm_type_label: string;
    code: string;
    number: string;
    year: number;
    title: string;
    ementa: string;
    source_url: string;
    content_sha256: string;
    validity_status: string;
    validity_status_label: string;
    validity_checked_at: string | null;
    fetched_at: string;
    fetched_on_br: string;
    validity_warning: string | null;
}

export interface NormListItem extends NormBase {
    href: string;
}

export interface NormDetail extends NormBase {
    created_at: string;
    updated_at: string;
}

export interface NormArticleItem {
    id: number;
    anchor_id: string;
    article_key: string;
    article_label: string;
    caput: string;
    paragraphs_json: unknown;
    incisos_json: unknown;
    full_text: string;
    revoked: boolean;
    revoked_by: string | null;
    redacao_dada_por: string | null;
    source_url: string;
    content_sha256: string;
    fetched_at: string;
    fetched_on_br: string;
}

export interface NormRevisionItem {
    id: number;
    article_key: string | null;
    change_kind: string;
    change_kind_label: string;
    previous_sha256: string | null;
    new_sha256: string;
    redacao_dada_por: string | null;
    revoked_by: string | null;
    source_url: string;
    detected_at: string;
}
