use laravel::auth::policy;
use laravel::crypt::Encrypted;
use laravel::model::{create, model};
use laravel::time::Timestamp;

use crate::models::{FirmUser, User};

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
    pub deleted_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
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
}
