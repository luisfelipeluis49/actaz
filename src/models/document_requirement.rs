use laravel::auth::policy;
use laravel::model::model;
use laravel::time::{Timestamp, civil};

use crate::models::{FirmUser, User};
use crate::support::lenient_encrypted::{LenientEncrypted, Unreadable};

pub const VALIDATE_DOCUMENTS_PERMISSION: &str = "documentos.validar";

pub const EXPECTED_KINDS: [&str; 8] = [
    "rg_cnh",
    "cpf",
    "comprovante_residencia",
    "procuracao",
    "contrato_social",
    "certidao",
    "comprovante_renda",
    "outro",
];

pub const DETECTED_KINDS: [&str; 9] = [
    "rg_cnh",
    "cpf",
    "comprovante_residencia",
    "procuracao",
    "contrato_social",
    "certidao",
    "comprovante_renda",
    "outro",
    "indeterminado",
];

pub const REQUIREMENT_STATUSES: [&str; 6] = [
    "pendente",
    "recebido",
    "em_validacao",
    "validado",
    "requer_atencao",
    "recusado",
];

pub fn expected_kind_label_pt(kind: &str) -> &'static str {
    match kind {
        "rg_cnh" => "RG / CNH",
        "cpf" => "CPF",
        "comprovante_residencia" => "Comprovante de residência",
        "procuracao" => "Procuração",
        "contrato_social" => "Contrato social",
        "certidao" => "Certidão",
        "comprovante_renda" => "Comprovante de renda",
        "outro" => "Outro",
        _ => "Indeterminado",
    }
}

#[model]
pub struct DocumentRequirement {
    pub id: i64,
    pub firm_id: i64,
    pub legal_case_id: i64,
    pub contact_id: i64,
    pub vault_document_id: Option<i64>,
    #[serde(skip)]
    pub label_encrypted: LenientEncrypted<String>,
    pub expected_kind: String,
    pub max_age_days: Option<i32>,
    pub status: String,
    pub manual_validation: bool,
    pub reviewed_by_id: Option<i64>,
    pub reviewed_at: Option<Timestamp>,
    #[default]
    #[serde(skip)]
    pub review_notes_encrypted: LenientEncrypted<String>,
    pub created_by_id: Option<i64>,
    #[default]
    pub portal_requested: bool,
    #[default]
    #[serde(skip)]
    pub portal_instruction_encrypted: LenientEncrypted<String>,
    pub portal_due_on: Option<civil::Date>,
    #[default]
    #[serde(skip)]
    pub portal_client_message_encrypted: LenientEncrypted<String>,
    pub portal_notified_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl DocumentRequirement {
    /// The name of the document for what leaves the page: the title of a file, an answer of the AI. Its kind stands in
    /// for a name that no key opens (#519).
    pub fn label_or_kind(&self) -> String {
        let label = self
            .label_encrypted
            .read("document_requirements", self.id)
            .ok()
            .flatten();
        label
            .cloned()
            .unwrap_or_else(|| expected_kind_label_pt(&self.expected_kind).to_owned())
    }

    pub async fn find_in_case(firm_id: i64, legal_case_id: i64, id: i64) -> laravel::Result<Self> {
        Self::query()
            .filter(Self::firm_id.eq(firm_id) & Self::legal_case_id.eq(legal_case_id) & Self::id.eq(id))
            .first()
            .await?
            .ok_or_else(|| laravel::abort(404))
    }
}

impl DocumentValidationResult {
    /// What the check found wrong. An unreadable list is a fault to tell, never "no issues" (#519).
    pub fn issues(&self) -> Result<Vec<String>, Unreadable> {
        let issues = self
            .issues_json_encrypted
            .read("document_validation_results", self.id)?;
        serde_json::from_str(issues.map(String::as_str).unwrap_or_default()).map_err(|_| Unreadable)
    }
}

pub struct DocumentRequirementPolicy;

#[policy]
impl DocumentRequirementPolicy {
    pub async fn view_any(user: &User, firm_id: i64) -> bool {
        FirmUser::user_has_permission(user.id, firm_id, VALIDATE_DOCUMENTS_PERMISSION)
            .await
            .unwrap_or(false)
            || FirmUser::user_has_permission(user.id, firm_id, "law.cases.view")
                .await
                .unwrap_or(false)
    }

    pub async fn manage(user: &User, firm_id: i64) -> bool {
        FirmUser::user_has_permission(user.id, firm_id, VALIDATE_DOCUMENTS_PERMISSION)
            .await
            .unwrap_or(false)
    }

    pub async fn validate(user: &User, requirement: &DocumentRequirement) -> bool {
        FirmUser::user_has_permission(user.id, requirement.firm_id, VALIDATE_DOCUMENTS_PERMISSION)
            .await
            .unwrap_or(false)
    }

    pub async fn decide(user: &User, requirement: &DocumentRequirement) -> bool {
        FirmUser::user_has_permission(user.id, requirement.firm_id, VALIDATE_DOCUMENTS_PERMISSION)
            .await
            .unwrap_or(false)
    }
}

#[model]
pub struct DocumentValidationResult {
    pub id: i64,
    pub firm_id: i64,
    pub requirement_id: i64,
    pub vault_document_id: i64,
    pub requested_by_id: Option<i64>,
    pub outcome: String,
    pub detected_kind: String,
    pub kind_matches: Option<bool>,
    pub legibility: String,
    pub detected_issue_date: Option<civil::Date>,
    pub detected_expiry_date: Option<civil::Date>,
    pub age_days: Option<i32>,
    pub within_max_age: Option<bool>,
    pub holder_name_matches: String,
    pub completeness: String,
    pub confidence: String,
    #[serde(skip)]
    pub issues_json_encrypted: LenientEncrypted<String>,
    #[default]
    #[serde(skip)]
    pub summary_encrypted: LenientEncrypted<String>,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub finish_reason: Option<String>,
    pub input_tokens: Option<i64>,
    pub output_tokens: Option<i64>,
    pub thought_tokens: Option<i64>,
    pub total_tokens: Option<i64>,
    pub request_id: Option<String>,
    pub created_at: Timestamp,
}
