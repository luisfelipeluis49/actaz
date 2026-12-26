use laravel::auth::policy;
use laravel::crypt::Encrypted;
use laravel::model::model;
use laravel::time::{Timestamp, civil};

use crate::models::{FirmUser, LGPD_MANAGE_PERMISSION, User};
use crate::support::lenient_encrypted::LenientEncrypted;

pub const DEFAULT_ANPD_DEADLINE_TEXT: &str =
    "3 dias úteis (prazo referencial da ANPD — validar com advogado antes do lançamento)";

#[model]
pub struct FirmSecurityPolicy {
    pub id: i64,
    pub firm_id: i64,
    pub default_case_confidentiality_level: String,
    pub default_vault_confidentiality_level: String,
    pub idle_timeout_minutes: Option<i32>,
    pub max_session_age_hours: Option<i32>,
    pub require_2fa_for_admins: bool,
    pub min_password_length: i32,
    pub require_password_complexity: bool,
    pub anpd_notification_deadline_text: String,
    pub last_key_rotation_at: Option<Timestamp>,
    /// Values of the whole installation that the last rotation could not finish.
    #[default]
    pub last_key_rotation_skipped: i64,
    pub backups_note: Option<String>,
    #[default]
    pub require_document_review: bool,
    pub revision: i64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl FirmSecurityPolicy {
    pub async fn for_firm(firm_id: i64) -> laravel::Result<Option<FirmSecurityPolicy>> {
        FirmSecurityPolicy::query()
            .filter(FirmSecurityPolicy::firm_id.eq(firm_id))
            .first()
            .await
    }

    pub async fn default_case_level(firm_id: i64) -> laravel::Result<String> {
        Ok(Self::for_firm(firm_id)
            .await?
            .map(|p| p.default_case_confidentiality_level)
            .unwrap_or_else(|| crate::models::confidentiality::LEVEL_CONFIDENCIAL.to_string()))
    }

    pub async fn default_vault_level(firm_id: i64) -> laravel::Result<String> {
        Ok(Self::for_firm(firm_id)
            .await?
            .map(|p| p.default_vault_confidentiality_level)
            .unwrap_or_else(|| crate::models::confidentiality::LEVEL_NORMAL.to_string()))
    }

    pub async fn require_document_review_for_firm(firm_id: i64) -> laravel::Result<bool> {
        Ok(Self::for_firm(firm_id)
            .await?
            .is_some_and(|p| p.require_document_review))
    }
}

pub struct FirmSecurityPolicyPolicy;

#[policy]
impl FirmSecurityPolicyPolicy {
    pub async fn view(user: &User, firm_id: i64) -> bool {
        FirmUser::user_has_permission(user.id, firm_id, "adm.users.manage")
            .await
            .unwrap_or(false)
            || FirmUser::user_has_permission(user.id, firm_id, LGPD_MANAGE_PERMISSION)
                .await
                .unwrap_or(false)
    }

    pub async fn manage(user: &User, firm_id: i64) -> bool {
        Self::view(user, firm_id).await
    }
}

#[model(table = "user_two_factor")]
pub struct UserTwoFactor {
    pub id: i64,
    pub user_id: i64,
    #[serde(skip)]
    pub totp_secret_encrypted: Encrypted<String>,
    #[serde(skip)]
    pub recovery_codes_hashes_encrypted: Encrypted<String>,
    pub enabled_at: Option<Timestamp>,
    pub failed_attempts: i32,
    pub locked_until: Option<Timestamp>,
    pub last_used_step: Option<i64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[model]
pub struct LoginAttempt {
    pub id: i64,
    pub email_hash: String,
    pub failed_attempts: i32,
    pub locked_until: Option<Timestamp>,
    pub last_failed_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[model]
pub struct ExportLog {
    pub id: i64,
    pub firm_id: i64,
    pub user_id: Option<i64>,
    pub export_kind: String,
    pub row_count: i64,
    pub created_at: Timestamp,
}

#[model]
pub struct SecurityIncident {
    pub id: i64,
    pub firm_id: i64,
    pub reported_by_user_id: Option<i64>,
    pub title: String,
    pub incident_type: String,
    pub detected_at: Timestamp,
    pub systems_affected: String,
    pub data_categories_affected: String,
    pub estimated_subjects_count: Option<i32>,
    pub severity: String,
    pub relevant_risk: bool,
    #[serde(skip)]
    pub containment_measures_encrypted: LenientEncrypted<String>,
    pub status: String,
    pub anpd_notified_at: Option<Timestamp>,
    pub subjects_notified_at: Option<Timestamp>,
    pub anpd_deadline_at: Option<Timestamp>,
    pub checklist_json: serde_json::Value,
    pub revision: i64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[model]
pub struct SecurityIncidentEvent {
    pub id: i64,
    pub firm_id: i64,
    pub incident_id: i64,
    pub actor_user_id: Option<i64>,
    pub actor_pseudonym: Option<String>,
    pub event_type: String,
    #[default]
    #[serde(skip)]
    pub summary_encrypted: LenientEncrypted<String>,
    pub created_at: Timestamp,
}

pub struct SecurityIncidentPolicy;

#[policy]
impl SecurityIncidentPolicy {
    pub async fn view_any(user: &User, firm_id: i64) -> bool {
        FirmUser::user_has_permission(user.id, firm_id, LGPD_MANAGE_PERMISSION)
            .await
            .unwrap_or(false)
            || FirmUser::user_has_permission(user.id, firm_id, "adm.users.manage")
                .await
                .unwrap_or(false)
    }

    pub async fn manage(user: &User, firm_id: i64) -> bool {
        Self::view_any(user, firm_id).await
    }
}

#[model]
pub struct LgpdGovernanceRecord {
    pub id: i64,
    pub firm_id: i64,
    pub dpo_name: Option<String>,
    pub dpo_email: Option<String>,
    pub dpo_phone: Option<String>,
    pub ripd_vault_document_id: Option<i64>,
    pub ripd_version: Option<String>,
    pub ripd_date: Option<civil::Date>,
    pub last_reviewed_on: Option<civil::Date>,
    pub reviewed_by_user_id: Option<i64>,
    #[default]
    #[serde(skip)]
    pub notes_encrypted: LenientEncrypted<String>,
    pub revision: i64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

pub struct LgpdGovernanceRecordPolicy;

#[policy]
impl LgpdGovernanceRecordPolicy {
    pub async fn view(user: &User, firm_id: i64) -> bool {
        FirmUser::user_has_permission(user.id, firm_id, LGPD_MANAGE_PERMISSION)
            .await
            .unwrap_or(false)
            || FirmUser::user_has_permission(user.id, firm_id, "adm.users.manage")
                .await
                .unwrap_or(false)
    }

    pub async fn manage(user: &User, firm_id: i64) -> bool {
        Self::view(user, firm_id).await
    }
}
