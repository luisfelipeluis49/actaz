// Certificate Custody Vault (#359) fixtures: page props, credentials, usage logs and bot filing views.
import { AUTH, FIRM, ME } from './filing-fixtures.mjs';

export { AUTH, FIRM, ME };

export const credential = (id, extra = {}) => ({
    id,
    user_id: ME,
    owner_name: 'Ana Souza',
    kind: 'cloud_a3',
    kind_label: 'Certificado A3 em Nuvem',
    provider: 'birdid',
    provider_label: 'BirdID',
    label: `Certificado ${id}`,
    subject_cn: 'ANA SOUZA:12345678900',
    oab_masked: 'SP ***456',
    issuer_cn: 'AC BirdID',
    serial_number: 'ABC123',
    expires_at: '2027-06-30T15:00:00Z',
    status: 'active',
    status_label: 'Ativo',
    consented_at: '2026-12-19T13:00:00Z',
    consent_version: '2026-12-19.v1',
    revoked_at: null,
    can_revoke: true,
    created_at: '2026-12-19T13:00:00Z',
    ...extra,
});

export const usageLog = (id, extra = {}) => ({
    id,
    credential_id: 9,
    user_id: ME,
    actor_label: 'Ana Souza',
    filing_package_id: null,
    action: 'enrolled',
    action_label: 'Credencial cadastrada',
    outcome: 'ok',
    court_code: null,
    created_at: '2026-12-19T13:00:00Z',
    ...extra,
});

export const credentialsProps = (extra = {}) => ({
    firm: FIRM,
    firm_a1_custody_enabled: false,
    firm_a1_opted_in_at: null,
    is_admin: true,
    can_enroll: true,
    credentials: [],
    usage_logs: [],
    cloud_a3_available: false,
    pje_mni_enabled: false,
    pje_rpa_enabled: false,
    own_cpf_on_file: true,
    member_cpfs: [],
    ...extra,
});

export const actorCredential = (id, extra = {}) => ({
    id,
    kind: 'cloud_a3',
    provider: 'birdid',
    label: `Certificado ${id}`,
    subject_cn: 'ANA SOUZA:12345678900',
    expires_at: '2027-06-30T15:00:00Z',
    ...extra,
});

export const botFiling = (extra = {}) => ({
    available_channels: ['pje_mni'],
    cloud_a3_available: false,
    actor_credentials: [actorCredential(42, { kind: 'a1_pfx', provider: 'a1_vault' })],
    preferred_channel: 'pje_mni',
    unavailable_reason: null,
    ...extra,
});
