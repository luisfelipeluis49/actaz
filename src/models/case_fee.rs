use laravel::auth::policy;
use laravel::model::model;

use crate::models::{FirmUserPolicy, LegalCase, LegalCasePolicy, User};
use crate::support::lenient_encrypted::LenientEncrypted;

#[model]
pub struct CaseFeeAgreement {
    pub id: i64,
    pub firm_id: i64,
    pub legal_case_id: i64,
    pub client_contact_id: Option<i64>,
    pub version: i32,
    pub supersedes_id: Option<i64>,
    pub fee_kind: String,
    pub amount_cents: Option<i64>,
    pub success_bps: Option<i32>,
    pub minimum_cents: Option<i64>,
    pub hourly_config_id: Option<i64>,
    #[default]
    #[serde(skip)]
    pub contract_reference_encrypted: LenientEncrypted<String>,
    pub contract_reference_date: Option<laravel::time::civil::Date>,
    pub contract_filed_on: Option<laravel::time::civil::Date>,
    #[default]
    #[serde(skip)]
    pub retention_clause_encrypted: LenientEncrypted<String>,
    pub effective_on: laravel::time::civil::Date,
    pub created_by: i64,
    pub created_at: laravel::time::Timestamp,
}

pub struct CaseFeeAgreementPolicy;

#[policy]
impl CaseFeeAgreementPolicy {
    pub async fn view(user: &User, agreement: &CaseFeeAgreement) -> bool {
        FirmUserPermission::has(user.id, agreement.firm_id, "finance.view").await
            && matches!(LegalCase::find_visible(user.id, agreement.firm_id, agreement.legal_case_id).await,
                Ok(legal_case) if LegalCasePolicy::view(user, &legal_case).await)
    }

    pub async fn manage(user: &User, agreement: &CaseFeeAgreement) -> bool {
        FirmUserPermission::has(user.id, agreement.firm_id, "finance.manage").await
            && matches!(LegalCase::find_visible(user.id, agreement.firm_id, agreement.legal_case_id).await,
                Ok(legal_case) if LegalCasePolicy::view(user, &legal_case).await)
    }
}

#[model]
pub struct CaseFeeEvent {
    pub id: i64,
    pub firm_id: i64,
    pub legal_case_id: i64,
    pub agreement_id: Option<i64>,
    pub event_kind: String,
    pub amount_cents: i64,
    pub stage: String,
    pub recognition_on: laravel::time::civil::Date,
    pub client_contact_id: Option<i64>,
    pub opposing_contact_id: Option<i64>,
    pub responsible_membership_id: Option<i64>,
    pub receivable_title_id: Option<i64>,
    pub settlement_id: Option<i64>,
    #[default]
    #[serde(skip)]
    pub evidence_reference_encrypted: LenientEncrypted<String>,
    #[default]
    #[serde(skip)]
    pub cancel_reason_encrypted: LenientEncrypted<String>,
    pub created_by: i64,
    pub created_at: laravel::time::Timestamp,
    pub updated_at: laravel::time::Timestamp,
}

pub struct CaseFeeEventPolicy;

#[policy]
impl CaseFeeEventPolicy {
    pub async fn view(user: &User, event: &CaseFeeEvent) -> bool {
        FirmUserPermission::has(user.id, event.firm_id, "finance.view").await
            && matches!(LegalCase::find_visible(user.id, event.firm_id, event.legal_case_id).await,
                Ok(legal_case) if LegalCasePolicy::view(user, &legal_case).await)
    }

    pub async fn manage(user: &User, event: &CaseFeeEvent) -> bool {
        FirmUserPermission::has(user.id, event.firm_id, "finance.manage").await
            && matches!(LegalCase::find_visible(user.id, event.firm_id, event.legal_case_id).await,
                Ok(legal_case) if LegalCasePolicy::view(user, &legal_case).await)
    }
}

#[model]
pub struct SucumbenciaSplitAgreement {
    pub id: i64,
    pub firm_id: i64,
    pub member_id: i64,
    pub firm_bps: i32,
    pub lawyer_bps: i32,
    #[serde(skip)]
    pub signed_reference_encrypted: LenientEncrypted<String>,
    pub valid_from: laravel::time::civil::Date,
    pub valid_until: Option<laravel::time::civil::Date>,
    pub created_by: i64,
    pub created_at: laravel::time::Timestamp,
}

pub struct SucumbenciaSplitAgreementPolicy;

#[policy]
impl SucumbenciaSplitAgreementPolicy {
    pub async fn view(user: &User, agreement: &SucumbenciaSplitAgreement) -> bool {
        FirmUserPermission::has(user.id, agreement.firm_id, "finance.view").await
    }

    pub async fn manage(user: &User, agreement: &SucumbenciaSplitAgreement) -> bool {
        FirmUserPermission::has(user.id, agreement.firm_id, "finance.manage").await
            && FirmUserPolicy::manage(user, agreement.firm_id).await
    }
}

struct FirmUserPermission;

impl FirmUserPermission {
    async fn has(user_id: i64, firm_id: i64, permission: &str) -> bool {
        crate::models::FirmUser::user_has_permission(user_id, firm_id, permission)
            .await
            .unwrap_or(false)
    }
}
