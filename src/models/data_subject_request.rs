use laravel::auth::policy;
use laravel::crypt::Encrypted;
use laravel::model::model;
use laravel::time::{Timestamp, civil};

use crate::models::{FirmUser, User};

pub const LGPD_MANAGE_PERMISSION: &str = "lgpd.gerir";

pub const REQUEST_TYPES: [&str; 8] = [
    "confirmacao",
    "acesso",
    "correcao",
    "anonimizacao_bloqueio_eliminacao",
    "portabilidade",
    "eliminacao",
    "informacao_compartilhamento",
    "revogacao_consentimento",
];

pub const PORTAL_REQUEST_TYPES: [&str; 5] = [
    "acesso",
    "portabilidade",
    "correcao",
    "eliminacao",
    "revogacao_consentimento",
];

pub const REQUEST_CHANNELS: [&str; 5] = ["manual", "website_form", "website_chatbot", "whatsapp", "client_portal"];

pub const REQUEST_STATUSES: [&str; 7] = [
    "recebida",
    "identidade_pendente",
    "em_analise",
    "atendida",
    "negada_parcial",
    "negada",
    "cancelada",
];

pub const OPEN_STATUSES: [&str; 3] = ["recebida", "identidade_pendente", "em_analise"];
pub const TERMINAL_STATUSES: [&str; 4] = ["atendida", "negada_parcial", "negada", "cancelada"];

#[model]
pub struct DataSubjectRequest {
    pub id: i64,
    pub firm_id: i64,
    pub contact_id: Option<i64>,
    pub request_type: String,
    pub channel: String,
    pub received_on: civil::Date,
    pub due_on: civil::Date,
    pub simplified_replied_at: Option<Timestamp>,
    pub status: String,
    pub identity_verified_at: Option<Timestamp>,
    pub identity_verified_by_user_id: Option<i64>,
    #[serde(skip)]
    pub identity_verification_method_encrypted: Option<Encrypted<String>>,
    pub created_by_user_id: Option<i64>,
    pub decided_by_user_id: Option<i64>,
    pub decided_at: Option<Timestamp>,
    #[serde(skip)]
    pub decision_reason_encrypted: Option<Encrypted<String>>,
    #[serde(skip)]
    pub response_text_encrypted: Option<Encrypted<String>>,
    pub response_sent_at: Option<Timestamp>,
    pub response_channel: Option<String>,
    pub export_vault_document_id: Option<i64>,
    pub export_status: Option<String>,
    pub export_expires_at: Option<Timestamp>,
    pub export_error_code: Option<String>,
    pub export_claimed_at: Option<Timestamp>,
    pub correction_task_id: Option<i64>,
    pub pseudonymized_at: Option<Timestamp>,
    #[default]
    pub revision: i64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl DataSubjectRequest {
    pub fn is_open(&self) -> bool {
        OPEN_STATUSES.contains(&self.status.as_str())
    }

    pub fn is_export_type(&self) -> bool {
        matches!(self.request_type.as_str(), "acesso" | "portabilidade")
    }

    pub fn is_deletion_type(&self) -> bool {
        matches!(
            self.request_type.as_str(),
            "eliminacao" | "anonimizacao_bloqueio_eliminacao"
        )
    }
}

pub struct DataSubjectRequestPolicy;

#[policy]
impl DataSubjectRequestPolicy {
    pub async fn view_any(user: &User, firm_id: i64) -> bool {
        FirmUser::user_has_permission(user.id, firm_id, LGPD_MANAGE_PERMISSION)
            .await
            .unwrap_or(false)
    }

    pub async fn view(user: &User, request: &DataSubjectRequest) -> bool {
        FirmUser::user_has_permission(user.id, request.firm_id, LGPD_MANAGE_PERMISSION)
            .await
            .unwrap_or(false)
    }

    pub async fn create(user: &User, firm_id: i64) -> bool {
        FirmUser::user_has_permission(user.id, firm_id, LGPD_MANAGE_PERMISSION)
            .await
            .unwrap_or(false)
    }

    pub async fn manage(user: &User, request: &DataSubjectRequest) -> bool {
        FirmUser::user_has_permission(user.id, request.firm_id, LGPD_MANAGE_PERMISSION)
            .await
            .unwrap_or(false)
    }
}

#[model]
pub struct DataSubjectRequestEvent {
    pub id: i64,
    pub firm_id: i64,
    pub request_id: i64,
    pub actor_user_id: Option<i64>,
    pub actor_kind: String,
    pub event_type: String,
    pub from_status: Option<String>,
    pub to_status: Option<String>,
    #[serde(skip)]
    pub summary_encrypted: Option<Encrypted<String>>,
    pub created_at: Timestamp,
}
