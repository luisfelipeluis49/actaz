//! Plain-language client explanations of judicial case acts (#220, ADR 0082).

use laravel::auth::policy;
use laravel::model::model;
use laravel::time::{Timestamp, civil};

use crate::models::{LegalCase, LegalCasePolicy, User};
use crate::support::lenient_encrypted::LenientEncrypted;

pub const SOURCE_PUBLICATION: &str = "publication";
pub const SOURCE_PROCESS_MOVEMENT: &str = "process_movement";
pub const SOURCE_KINDS: [&str; 2] = [SOURCE_PUBLICATION, SOURCE_PROCESS_MOVEMENT];

pub const ACT_CITACAO: &str = "citacao";
pub const ACT_AUDIENCIA: &str = "audiencia";
pub const ACT_SENTENCA: &str = "sentenca";
pub const ACT_TRANSITO: &str = "transito";
pub const ACT_DESPACHO: &str = "despacho";
pub const ACT_DECISAO: &str = "decisao";
pub const ACT_PUBLICACAO: &str = "publicacao";
pub const ACT_MOVIMENTACAO: &str = "movimentacao";

pub const ACT_KINDS: [&str; 8] = [
    ACT_CITACAO,
    ACT_AUDIENCIA,
    ACT_SENTENCA,
    ACT_TRANSITO,
    ACT_DESPACHO,
    ACT_DECISAO,
    ACT_PUBLICACAO,
    ACT_MOVIMENTACAO,
];

pub const STATUS_DRAFT: &str = "draft";
pub const STATUS_APPROVED: &str = "approved";
pub const STATUS_SENT: &str = "sent";
pub const STATUS_REJECTED: &str = "rejected";

pub const CHANNEL_SESSION_24H: &str = "session_24h";
pub const CHANNEL_UTILITY_TEMPLATE: &str = "utility_template";

pub fn act_kind_label_pt(kind: &str) -> &'static str {
    match kind {
        ACT_CITACAO => "Citação",
        ACT_AUDIENCIA => "Audiência",
        ACT_SENTENCA => "Sentença",
        ACT_TRANSITO => "Trânsito em julgado",
        ACT_DESPACHO => "Despacho",
        ACT_DECISAO => "Decisão",
        ACT_PUBLICACAO => "Publicação",
        _ => "Movimentação processual",
    }
}

pub fn status_label_pt(status: &str) -> &'static str {
    match status {
        STATUS_DRAFT => "Rascunho aguardando aprovação",
        STATUS_APPROVED => "Aprovada pelo advogado",
        STATUS_SENT => "Enviada ao cliente",
        STATUS_REJECTED => "Rejeitada",
        _ => "Rascunho",
    }
}

#[model]
pub struct CaseActExplanation {
    pub id: i64,
    pub firm_id: i64,
    pub legal_case_id: i64,
    pub contact_id: Option<i64>,
    pub source_kind: String,
    pub source_id: i64,
    pub act_kind: String,
    pub act_date: Option<civil::Date>,
    #[serde(skip)]
    pub structured_facts_json_encrypted: LenientEncrypted<String>,
    #[serde(skip)]
    pub draft_text_encrypted: LenientEncrypted<String>,
    #[default]
    #[serde(skip)]
    pub approved_text_encrypted: LenientEncrypted<String>,
    #[default]
    pub status: String,
    #[default]
    pub used_fallback: bool,
    pub guard_rejected_tokens_json: serde_json::Value,
    pub model_name: Option<String>,
    #[default]
    pub portal_visible: bool,
    pub whatsapp_sent_at: Option<Timestamp>,
    pub whatsapp_channel_mode: Option<String>,
    pub generated_by_user_id: Option<i64>,
    pub approved_by_user_id: Option<i64>,
    pub approved_at: Option<Timestamp>,
    pub rejected_by_user_id: Option<i64>,
    pub rejected_at: Option<Timestamp>,
    #[default]
    pub revision: i64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl CaseActExplanation {
    pub fn is_terminal(&self) -> bool {
        matches!(self.status.as_str(), STATUS_SENT | STATUS_REJECTED)
    }

    pub fn guard_rejected_tokens(&self) -> Vec<String> {
        self.guard_rejected_tokens_json
            .as_array()
            .map(|items| items.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
            .unwrap_or_default()
    }
}

pub struct CaseActExplanationPolicy;

#[policy]
impl CaseActExplanationPolicy {
    pub async fn view(user: &User, legal_case: &LegalCase) -> bool {
        LegalCasePolicy::view(user, legal_case).await
    }

    pub async fn manage(user: &User, legal_case: &LegalCase) -> bool {
        LegalCasePolicy::update(user, legal_case).await
    }
}
