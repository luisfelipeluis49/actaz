//! Certificate custody vault credentials and append-only usage logs (#359, ADR 0079).

use laravel::auth::policy;
use laravel::model::model;
use laravel::time::Timestamp;

use crate::models::{Firm, FirmPolicy, FirmUser, User};
use crate::support::lenient_encrypted::LenientEncrypted;

pub const KIND_CLOUD_A3: &str = "cloud_a3";
pub const KIND_A1_PFX: &str = "a1_pfx";

pub const PROVIDER_BIRDID: &str = "birdid";
pub const PROVIDER_VIDAAS: &str = "vidaas";
pub const PROVIDER_SAFEID: &str = "safeid";
pub const PROVIDER_A1_VAULT: &str = "a1_vault";

pub const CLOUD_A3_PROVIDERS: [&str; 3] = [PROVIDER_BIRDID, PROVIDER_VIDAAS, PROVIDER_SAFEID];

pub const STATUS_ACTIVE: &str = "active";
pub const STATUS_REVOKED: &str = "revoked";
pub const STATUS_EXPIRED: &str = "expired";

pub const ACTION_ENROLLED: &str = "enrolled";
pub const ACTION_SIGNED_HASH: &str = "signed_hash";
pub const ACTION_MNI_AUTH: &str = "mni_auth";
pub const ACTION_RPA_AUTH: &str = "rpa_auth";
pub const ACTION_REVOKED_PURGED: &str = "revoked_purged";
/// A test petition to a court's test environment, never a real filing.
pub const ACTION_HOMOLOGATION_TEST: &str = "homologation_test";

pub const OUTCOME_OK: &str = "ok";
pub const OUTCOME_DENIED: &str = "denied";
pub const OUTCOME_ERROR: &str = "error";

#[model]
pub struct FilingCredential {
    pub id: i64,
    pub firm_id: i64,
    pub user_id: i64,
    pub kind: String,
    pub provider: String,
    pub label: String,
    pub subject_cn: String,
    pub oab_masked: Option<String>,
    pub issuer_cn: Option<String>,
    pub serial_number: Option<String>,
    pub expires_at: Option<Timestamp>,
    #[default]
    pub status: String,
    pub consented_at: Timestamp,
    pub consent_version: String,
    #[default]
    #[serde(skip)]
    pub wrapped_dek: Option<String>,
    #[default]
    #[serde(skip)]
    pub pfx_ciphertext: Option<Vec<u8>>,
    #[default]
    #[serde(skip)]
    pub pin_ciphertext: Option<Vec<u8>>,
    #[default]
    #[serde(skip)]
    pub cloud_credential_ref_encrypted: LenientEncrypted<String>,
    pub revoked_at: Option<Timestamp>,
    pub revoked_by_user_id: Option<i64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl FilingCredential {
    /// The reference at the provider of the cloud certificate. One that no key opens is as good as none.
    pub fn cloud_reference(&self) -> Option<&String> {
        self.cloud_credential_ref_encrypted
            .read("filing_credentials", self.id)
            .ok()
            .flatten()
    }
}

#[model]
pub struct CertificateUsageLog {
    pub id: i64,
    pub firm_id: i64,
    pub credential_id: Option<i64>,
    pub user_id: Option<i64>,
    pub actor_pseudonym: Option<String>,
    pub filing_package_id: Option<i64>,
    pub action: String,
    pub outcome: String,
    pub court_code: Option<String>,
    pub created_at: Timestamp,
}

pub struct FilingCredentialPolicy;

#[policy]
impl FilingCredentialPolicy {
    pub async fn view_any(user: &User, firm_id: &i64) -> bool {
        FirmUser::user_has_permission(user.id, *firm_id, "law.cases.view")
            .await
            .unwrap_or(false)
    }

    pub async fn enroll(user: &User, firm_id: &i64) -> bool {
        FirmUser::user_has_permission(user.id, *firm_id, "law.cases.manage")
            .await
            .unwrap_or(false)
    }

    pub async fn manage_a1_opt_in(user: &User, firm: &Firm) -> bool {
        let Ok(Some(member)) = FirmUser::active_in_firm(user.id, firm.id).await else {
            return false;
        };
        FirmPolicy::site_identity_administrator(&member).await.unwrap_or(false)
    }

    pub async fn revoke(user: &User, credential: &FilingCredential) -> bool {
        let Ok(Some(member)) = FirmUser::active_in_firm(user.id, credential.firm_id).await else {
            return false;
        };
        if credential.user_id == user.id {
            return true;
        }
        FirmPolicy::site_identity_administrator(&member).await.unwrap_or(false)
    }
}

impl FilingCredential {
    pub fn is_usable_at(&self, now: Timestamp) -> bool {
        if self.status != STATUS_ACTIVE {
            return false;
        }
        self.expires_at.is_none_or(|exp| exp > now)
    }
}

pub fn kind_label(kind: &str) -> &'static str {
    match kind {
        KIND_CLOUD_A3 => "Certificado A3 em Nuvem",
        KIND_A1_PFX => "Certificado A1 (Custódia)",
        _ => "Desconhecido",
    }
}

pub fn provider_label(provider: &str) -> &'static str {
    match provider {
        PROVIDER_BIRDID => "BirdID",
        PROVIDER_VIDAAS => "VIDaaS",
        PROVIDER_SAFEID => "SafeID",
        PROVIDER_A1_VAULT => "Cofre A1 ActaZ",
        _ => "Outro",
    }
}

pub fn status_label(status: &str) -> &'static str {
    match status {
        STATUS_ACTIVE => "Ativo",
        STATUS_REVOKED => "Revogado",
        STATUS_EXPIRED => "Expirado",
        _ => "Desconhecido",
    }
}

pub fn action_label(action: &str) -> &'static str {
    match action {
        ACTION_ENROLLED => "Credencial cadastrada",
        ACTION_SIGNED_HASH => "Assinatura de hash (Cloud A3)",
        ACTION_MNI_AUTH => "Autenticação MNI",
        ACTION_RPA_AUTH => "Autenticação RPA",
        ACTION_REVOKED_PURGED => "Revogada e eliminada",
        ACTION_HOMOLOGATION_TEST => "Teste em ambiente de homologação",
        _ => "Evento",
    }
}
