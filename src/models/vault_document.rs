use laravel::auth::policy;
use laravel::crypt::Encrypted;
use laravel::model::{create, model};
use laravel::time::{Timestamp, civil};

use crate::models::{
    CONFIDENTIAL_VIEW_ALL_PERMISSION, FirmUser, LEVEL_CONFIDENCIAL, LEVEL_NORMAL, LEVEL_SIGILOSO, LegalCase,
    LegalCasePolicy, User,
};

pub const MANAGE_LIFECYCLE_PERMISSION: &str = "documentos.gerir_ciclo";
pub const DISPOSE_PERMISSION: &str = "documentos.descartar";

pub const STATE_SOLICITADO: &str = "solicitado";
pub const STATE_RASCUNHO: &str = "rascunho";
pub const STATE_EM_REVISAO: &str = "em_revisao";
pub const STATE_APROVADO: &str = "aprovado";
pub const STATE_EM_ASSINATURA: &str = "em_assinatura";
pub const STATE_ASSINADO: &str = "assinado";
pub const STATE_ARQUIVADO: &str = "arquivado";
pub const STATE_RETENCAO: &str = "retencao";
pub const STATE_DESCARTADO: &str = "descartado";

pub const LIFECYCLE_STATES: [&str; 9] = [
    STATE_SOLICITADO,
    STATE_RASCUNHO,
    STATE_EM_REVISAO,
    STATE_APROVADO,
    STATE_EM_ASSINATURA,
    STATE_ASSINADO,
    STATE_ARQUIVADO,
    STATE_RETENCAO,
    STATE_DESCARTADO,
];

pub const ORIGIN_NATO_DIGITAL: &str = "nato_digital";
pub const ORIGIN_DIGITALIZADO: &str = "digitalizado";

#[model]
pub struct VaultDocument {
    pub id: i64,
    pub firm_id: i64,
    #[serde(skip)]
    pub title_encrypted: String,
    pub kind: String,
    pub legal_case_id: Option<i64>,
    pub contact_id: Option<i64>,
    pub uploaded_by_id: Option<i64>,
    #[default]
    pub retention_obligation: bool,
    #[default]
    pub confidentiality_level: String,
    #[default]
    pub erased_at: Option<Timestamp>,
    #[serde(skip)]
    pub disk: String,
    #[serde(skip)]
    pub storage_path: String,
    #[serde(skip)]
    pub data_key_encrypted: String,
    pub mime_type: String,
    pub size_bytes: i64,
    pub sha256: String,
    pub source_filing_proof_id: Option<i64>,
    #[default]
    #[serde(skip)]
    pub transcript_encrypted: Option<Encrypted<String>>,
    #[default]
    pub transcript_model: Option<String>,
    #[default]
    pub transcribed_at: Option<Timestamp>,
    #[default]
    pub external_connector: Option<String>,
    #[default]
    pub external_drive_id: Option<String>,
    #[default]
    pub external_item_id: Option<String>,
    #[default]
    pub external_etag: Option<String>,
    #[default]
    pub lifecycle_state: String,
    #[default]
    pub requires_review: bool,
    #[default]
    pub draft_author_id: Option<i64>,
    #[default]
    pub current_version_number: i32,
    #[default]
    pub revision: i64,
    #[default]
    pub document_origin: String,
    #[default]
    pub digitized_at: Option<civil::Date>,
    #[default]
    #[serde(skip)]
    pub digitized_by_name_encrypted: Option<Encrypted<String>>,
    #[default]
    pub digitization_document_type: Option<String>,
    #[default]
    #[serde(skip)]
    pub digitization_process_encrypted: Option<Encrypted<String>>,
    #[default]
    pub last_integrity_check_at: Option<Timestamp>,
    #[default]
    pub last_integrity_status: Option<String>,
    #[default]
    pub archived_at: Option<Timestamp>,
    #[default]
    pub retention_ends_on: Option<civil::Date>,
    #[default]
    pub legal_hold: bool,
    #[default]
    #[serde(skip)]
    pub legal_hold_reason_encrypted: Option<Encrypted<String>>,
    #[default]
    pub legal_hold_by_id: Option<i64>,
    #[default]
    pub legal_hold_at: Option<Timestamp>,
    pub deleted_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[model]
pub struct VaultDocumentVersion {
    pub id: i64,
    pub firm_id: i64,
    pub document_id: i64,
    pub version_number: i32,
    #[serde(skip)]
    pub disk: String,
    #[serde(skip)]
    pub storage_path: String,
    #[serde(skip)]
    pub data_key_encrypted: String,
    pub mime_type: String,
    pub size_bytes: i64,
    pub sha256: String,
    pub uploaded_by_id: Option<i64>,
    #[default]
    #[serde(skip)]
    pub change_note_encrypted: Option<Encrypted<String>>,
    #[default]
    pub restored_from_version_id: Option<i64>,
    #[default]
    pub erased_at: Option<Timestamp>,
    pub created_at: Timestamp,
}

#[model]
pub struct VaultDocumentLifecycleLog {
    pub id: i64,
    pub firm_id: i64,
    pub document_id: i64,
    pub user_id: Option<i64>,
    #[default]
    pub user_pseudonym: Option<String>,
    pub from_state: Option<String>,
    pub to_state: String,
    #[default]
    #[serde(skip)]
    pub reason_encrypted: Option<Encrypted<String>>,
    #[default]
    pub outside_platform_signed: bool,
    pub created_at: Timestamp,
}

#[model]
pub struct VaultRetentionPolicy {
    pub id: i64,
    pub firm_id: i64,
    pub document_kind: String,
    pub retention_years: i32,
    pub legal_floor_years: i32,
    pub updated_by_id: Option<i64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[model]
pub struct VaultDisposalRequest {
    pub id: i64,
    pub firm_id: i64,
    pub requested_by_id: Option<i64>,
    #[default]
    pub requested_by_pseudonym: Option<String>,
    #[serde(skip)]
    pub reason_encrypted: Encrypted<String>,
    #[default]
    pub status: String,
    #[default]
    pub decided_by_id: Option<i64>,
    #[default]
    pub decided_by_pseudonym: Option<String>,
    #[default]
    pub decided_at: Option<Timestamp>,
    #[default]
    #[serde(skip)]
    pub decision_note_encrypted: Option<Encrypted<String>>,
    #[default]
    pub revision: i64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[model]
pub struct VaultDisposalTerm {
    pub id: i64,
    pub firm_id: i64,
    pub disposal_request_id: i64,
    pub requested_by_id: Option<i64>,
    #[default]
    pub requested_by_pseudonym: Option<String>,
    pub approved_by_id: Option<i64>,
    #[default]
    pub approved_by_pseudonym: Option<String>,
    #[serde(skip)]
    pub reason_encrypted: Encrypted<String>,
    pub items_json: serde_json::Value,
    pub disposed_at: Timestamp,
}

#[model]
pub struct VaultAccessLog {
    pub id: i64,
    pub firm_id: i64,
    pub document_id: i64,
    pub user_id: i64,
    pub action: String,
    pub created_at: Timestamp,
}

impl VaultAccessLog {
    pub async fn record(firm_id: i64, document_id: i64, user_id: i64, action: &str) -> laravel::Result<()> {
        create!(VaultAccessLog {
            firm_id,
            document_id,
            user_id,
            action: action.to_string(),
            created_at: laravel::now().timestamp(),
        })
        .await?;
        Ok(())
    }
}

pub struct VaultDocumentPolicy;

#[policy]
impl VaultDocumentPolicy {
    pub async fn view(user: &User, firm_id: &i64) -> bool {
        FirmUser::user_has_permission(user.id, *firm_id, "law.vault.view")
            .await
            .unwrap_or(false)
    }

    pub async fn upload(user: &User, firm_id: &i64) -> bool {
        FirmUser::user_has_permission(user.id, *firm_id, "law.vault.manage")
            .await
            .unwrap_or(false)
    }

    pub async fn delete(user: &User, document: &VaultDocument) -> bool {
        document.deleted_at.is_none()
            && FirmUser::user_has_permission(user.id, document.firm_id, "law.vault.manage")
                .await
                .unwrap_or(false)
    }

    pub async fn manage_lifecycle(user: &User, firm_id: &i64) -> bool {
        FirmUser::user_has_permission(user.id, *firm_id, MANAGE_LIFECYCLE_PERMISSION)
            .await
            .unwrap_or(false)
    }

    pub async fn dispose(user: &User, firm_id: &i64) -> bool {
        FirmUser::user_has_permission(user.id, *firm_id, DISPOSE_PERMISSION)
            .await
            .unwrap_or(false)
    }
}

impl VaultDocument {
    pub async fn is_visible_to(&self, user: &User) -> laravel::Result<bool> {
        if self.firm_id <= 0 {
            return Ok(false);
        }
        if let Some(case_id) = self.legal_case_id {
            let case = LegalCase::query()
                .filter(LegalCase::id.eq(case_id) & LegalCase::visible_to(user.id, self.firm_id))
                .first()
                .await?;
            let Some(case) = case else {
                return Ok(false);
            };
            if !LegalCasePolicy::view(user, &case).await {
                return Ok(false);
            }
            if case.is_sealed || self.confidentiality_level == LEVEL_SIGILOSO {
                return Ok(case.is_sealed
                    || self.uploaded_by_id == Some(user.id)
                    || FirmUser::user_has_permission(user.id, self.firm_id, "law.cases.all.view")
                        .await
                        .unwrap_or(false)
                    || FirmUser::user_has_permission(user.id, self.firm_id, "law.cases.sealed.manage")
                        .await
                        .unwrap_or(false));
            }
            if self.confidentiality_level == LEVEL_NORMAL {
                return Ok(true);
            }
            if self.confidentiality_level == LEVEL_CONFIDENCIAL {
                if self.uploaded_by_id == Some(user.id)
                    || case.responsible_user_id == Some(user.id)
                    || crate::models::CaseMember::is_member(case.id, user.id)
                        .await
                        .unwrap_or(false)
                    || crate::models::BreakGlassRequest::has_active_grant(self.firm_id, case.id, user.id)
                        .await
                        .unwrap_or(false)
                    || FirmUser::user_has_permission(user.id, self.firm_id, CONFIDENTIAL_VIEW_ALL_PERMISSION)
                        .await
                        .unwrap_or(false)
                    || FirmUser::user_has_permission(user.id, self.firm_id, "law.cases.all.view")
                        .await
                        .unwrap_or(false)
                {
                    return Ok(true);
                }
                return Ok(false);
            }
        }

        match self.confidentiality_level.as_str() {
            LEVEL_NORMAL => Ok(true),
            LEVEL_CONFIDENCIAL => {
                if self.uploaded_by_id == Some(user.id) {
                    return Ok(true);
                }
                if FirmUser::user_has_permission(user.id, self.firm_id, CONFIDENTIAL_VIEW_ALL_PERMISSION)
                    .await
                    .unwrap_or(false)
                    || FirmUser::user_has_permission(user.id, self.firm_id, "law.cases.all.view")
                        .await
                        .unwrap_or(false)
                {
                    return Ok(true);
                }
                Ok(false)
            }
            LEVEL_SIGILOSO => Ok(self.uploaded_by_id == Some(user.id)
                || FirmUser::user_has_permission(user.id, self.firm_id, "law.cases.all.view")
                    .await
                    .unwrap_or(false)
                || FirmUser::user_has_permission(user.id, self.firm_id, "law.cases.sealed.manage")
                    .await
                    .unwrap_or(false)),
            _ => Ok(false),
        }
    }
}
