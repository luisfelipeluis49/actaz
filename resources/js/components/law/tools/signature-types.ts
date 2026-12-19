export const SIGNATURES_PAGE = '/erp/juridico/assinaturas';

export interface SignerRow {
    position: number;
    name: string;
    email: string;
    status: string;
    signed_at: string | null;
}

export interface RequestRow {
    id: number;
    status: string;
    revision: number;
    provider: string | null;
    document_title: string | null;
    document_sha256: string;
    vault_version_number: number;
    sent_at: string | null;
    signed_at: string | null;
    signed_sha256: string | null;
    created_at: string;
    signers: SignerRow[];
    can_send: boolean;
    can_consult: boolean;
    can_cancel: boolean;
}

export interface EventRow {
    action: string;
    from_status: string | null;
    to_status: string | null;
    actor: string | null;
    created_at: string;
}
