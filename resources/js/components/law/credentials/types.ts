/** Props of the Certificate Custody Vault page, mirroring `handlers/law/filing_credentials.rs` (#359). */

export interface CredentialView {
    id: number;
    user_id: number;
    owner_name: string | null;
    kind: string;
    kind_label: string;
    provider: string;
    provider_label: string;
    label: string;
    subject_cn: string;
    oab_masked: string | null;
    issuer_cn: string | null;
    serial_number: string | null;
    expires_at: string | null;
    status: string;
    status_label: string;
    consented_at: string;
    consent_version: string;
    revoked_at: string | null;
    can_revoke: boolean;
    created_at: string;
}

/** A member of the firm and the CPF an administrator recorded, always masked. */
export interface MemberCpfView {
    user_id: number;
    name: string;
    cpf_masked: string | null;
    cpf_unreadable: boolean;
}

export interface UsageLogView {
    id: number;
    credential_id: number | null;
    user_id: number | null;
    actor_label: string | null;
    filing_package_id: number | null;
    action: string;
    action_label: string;
    outcome: string;
    court_code: string | null;
    created_at: string;
}

export interface FirmCustodyState {
    enabled: boolean;
    optedInAt: string | null;
    isAdmin: boolean;
}
