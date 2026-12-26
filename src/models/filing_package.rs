//! Assisted court-filing packages, attachments, and attempts (#212, ADR 0079).

use laravel::auth::policy;
use laravel::model::model;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::models::{FirmUser, LegalCase, User};
use crate::support::lenient_encrypted::{LenientEncrypted, UNREADABLE_TEXT, Unreadable, report_unreadable};

pub const STATUS_DRAFT: &str = "draft";
pub const STATUS_READY_FOR_CONFIRMATION: &str = "ready_for_confirmation";
pub const STATUS_CONFIRMED: &str = "confirmed";
pub const STATUS_SUBMITTING: &str = "submitting";
pub const STATUS_FILED: &str = "filed";
pub const STATUS_HANDOFF_REQUIRED: &str = "handoff_required";
pub const STATUS_CANCELLED: &str = "cancelled";

pub const PACKAGE_STATUSES: [&str; 7] = [
    STATUS_DRAFT,
    STATUS_READY_FOR_CONFIRMATION,
    STATUS_CONFIRMED,
    STATUS_SUBMITTING,
    STATUS_FILED,
    STATUS_HANDOFF_REQUIRED,
    STATUS_CANCELLED,
];

pub const PETITION_KINDS: [&str; 6] = [
    "peticao_inicial",
    "contestacao",
    "recurso",
    "manifestacao",
    "cumprimento",
    "outro",
];

pub const ATTACHMENT_ROLES: [&str; 5] = ["petition", "procuracao", "evidence", "guia", "other"];

pub const ATTEMPT_STATUS_SUBMITTED: &str = "submitted";
pub const ATTEMPT_STATUS_FAILED: &str = "failed";
pub const ATTEMPT_STATUS_HANDOFF_REQUIRED: &str = "handoff_required";

pub const SEALED_PACKAGE_PLACEHOLDER: &str = "Pacote sigiloso";
pub const SEALED_ATTACHMENT_PLACEHOLDER: &str = "Anexo sigiloso";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SealedFilingPackageMetadata {
    pub title: String,
    pub cnj_number: String,
    pub classe_processual: Option<String>,
    pub assunto_processual: Option<String>,
    pub notes: Option<String>,
}

#[derive(Clone, Debug)]
pub struct ResolvedPackageMetadata {
    pub title: String,
    pub cnj_number: String,
    pub classe_processual: Option<String>,
    pub assunto_processual: Option<String>,
    pub notes: Option<String>,
}

#[model]
pub struct FilingPackage {
    pub id: i64,
    pub firm_id: i64,
    pub legal_case_id: i64,
    pub deadline_id: Option<i64>,
    pub title: String,
    pub cnj_number: String,
    pub court_code: String,
    pub court_system: String,
    pub petition_kind: String,
    pub classe_processual: Option<String>,
    pub assunto_processual: Option<String>,
    pub notes: Option<String>,
    #[default]
    #[serde(skip)]
    pub sealed_metadata_encrypted: LenientEncrypted<String>,
    #[default]
    pub status: String,
    #[default]
    pub preflight_passed: bool,
    #[default]
    pub preflight_report: serde_json::Value,
    pub created_by_user_id: Option<i64>,
    pub confirmed_by_user_id: Option<i64>,
    pub confirmed_at: Option<Timestamp>,
    pub confirmation_sha256: Option<String>,
    #[default]
    pub double_check_required: bool,
    pub double_checked_by_user_id: Option<i64>,
    pub double_checked_at: Option<Timestamp>,
    pub filed_by_user_id: Option<i64>,
    pub filed_at: Option<Timestamp>,
    #[default]
    #[serde(skip)]
    pub protocol_number_encrypted: LenientEncrypted<String>,
    /// Second distinct protocol returned in the same inconclusive court reply (#457).
    /// Persisted encrypted so page reloads show every number until a human resolves the handoff.
    #[default]
    #[serde(skip)]
    pub secondary_protocol_encrypted: LenientEncrypted<String>,
    /// True when `protocol_number_encrypted` was extracted from an unclear/non-success reply
    /// rather than a clean `sucesso=true` response (#457). Unconfirmed numbers do not lock out
    /// a different manual receipt or an explicit court-check clearance with a written reason.
    #[default]
    pub protocol_unconfirmed: bool,
    /// The court's own date and time for a confirmed `protocol_number_encrypted`, saved together with it (#457).
    /// `filed_at` is set only when the filing is complete.
    pub court_filed_at: Option<Timestamp>,
    pub filing_proof_id: Option<i64>,
    pub receipt_vault_document_id: Option<i64>,
    #[default]
    pub handoff_requires_court_check: bool,
    pub court_checked_by_user_id: Option<i64>,
    pub court_checked_at: Option<Timestamp>,
    /// Lawyer's written court-check discard justification, stored encrypted for every case (#457).
    #[default]
    #[serde(skip)]
    pub court_check_reason_encrypted: LenientEncrypted<String>,
    #[default]
    pub revision: i64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[model]
pub struct FilingPackageAttachment {
    pub id: i64,
    pub firm_id: i64,
    pub filing_package_id: i64,
    pub vault_document_id: i64,
    pub role: String,
    pub position: i32,
    pub label: String,
    #[default]
    #[serde(skip)]
    pub sealed_label_encrypted: LenientEncrypted<String>,
    pub document_sha256: String,
    pub size_bytes: i64,
    pub mime_type: String,
    pub created_at: Timestamp,
}

#[model]
pub struct FilingAttempt {
    pub id: i64,
    pub firm_id: i64,
    pub filing_package_id: i64,
    pub filer_channel: String,
    pub actor_user_id: Option<i64>,
    pub status: String,
    pub error_code: Option<String>,
    pub receipt_sha256: Option<String>,
    /// The number of this answer of the court, kept whatever happens to the package afterwards (#457).
    #[default]
    #[serde(skip)]
    pub protocol_number_encrypted: LenientEncrypted<String>,
    #[default]
    #[serde(skip)]
    pub secondary_protocol_encrypted: LenientEncrypted<String>,
    #[default]
    #[serde(skip)]
    pub recovery_key: Option<String>,
    /// The court's own date and time for `protocol_number_encrypted` (#457).
    pub court_filed_at: Option<Timestamp>,
    pub created_at: Timestamp,
}

const PACKAGES: &str = "filing_packages";
const ATTACHMENTS: &str = "filing_package_attachments";
const LOST_METADATA: &str =
    "Os dados guardados deste pacote estão ilegíveis. Cancele-o e crie outro, ou fale com o suporte.";
const LOST_LABEL: &str = "O nome de um anexo deste pacote está ilegível. Remova o anexo e inclua o documento de novo.";

impl FilingAttempt {
    /// For the page: a number that no key opens is named as such, because the lawyer must know that there is one.
    pub fn court_numbers(&self) -> Vec<String> {
        [&self.protocol_number_encrypted, &self.secondary_protocol_encrypted]
            .into_iter()
            .filter_map(|number| number.shown("filing_attempts", self.id))
            .collect()
    }
}

pub struct FilingPackagePolicy;

#[policy]
impl FilingPackagePolicy {
    pub async fn view_any(user: &User, firm_id: &i64) -> bool {
        FirmUser::user_has_permission(user.id, *firm_id, "law.cases.view")
            .await
            .unwrap_or(false)
    }

    pub async fn create(user: &User, firm_id: &i64) -> bool {
        FirmUser::user_has_permission(user.id, *firm_id, "law.cases.manage")
            .await
            .unwrap_or(false)
    }

    pub async fn view(user: &User, package: &FilingPackage) -> bool {
        FirmUser::user_has_permission(user.id, package.firm_id, "law.cases.view")
            .await
            .unwrap_or(false)
            && LegalCase::can_view_id(user.id, package.firm_id, Some(package.legal_case_id))
                .await
                .unwrap_or(false)
    }

    pub async fn manage(user: &User, package: &FilingPackage) -> bool {
        FirmUser::user_has_permission(user.id, package.firm_id, "law.cases.manage")
            .await
            .unwrap_or(false)
            && LegalCase::can_view_id(user.id, package.firm_id, Some(package.legal_case_id))
                .await
                .unwrap_or(false)
    }

    pub async fn double_check(user: &User, package: &FilingPackage) -> bool {
        FirmUser::user_has_permission(user.id, package.firm_id, "law.deadlines.double_check")
            .await
            .unwrap_or(false)
            && LegalCase::can_view_id(user.id, package.firm_id, Some(package.legal_case_id))
                .await
                .unwrap_or(false)
    }
}

impl FilingPackage {
    /// Returns the package and its case if the user may see it; uniform 404 otherwise.
    pub async fn find_visible(
        user: &User,
        firm_id: i64,
        package_id: i64,
    ) -> laravel::Result<(FilingPackage, LegalCase)> {
        let package = FilingPackage::query()
            .filter(
                FilingPackage::id.eq(package_id)
                    & FilingPackage::firm_id.eq(firm_id)
                    & FilingPackage::legal_case_id.is_in(LegalCase::visible_ids(user.id, firm_id)),
            )
            .first()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        let legal_case = LegalCase::find_visible(user.id, firm_id, package.legal_case_id).await?;
        Ok((package, legal_case))
    }

    pub fn is_terminal(&self) -> bool {
        matches!(self.status.as_str(), STATUS_FILED | STATUS_CANCELLED)
    }

    /// What a page shows. Never for the court: see [`FilingPackage::resolved_metadata`].
    pub fn shown_metadata(&self) -> laravel::Result<ResolvedPackageMetadata> {
        if !self.sealed_metadata_encrypted.is_unreadable() {
            return self.resolved_metadata();
        }
        report_unreadable(PACKAGES, self.id);
        Ok(ResolvedPackageMetadata {
            title: UNREADABLE_TEXT.to_owned(),
            cnj_number: UNREADABLE_TEXT.to_owned(),
            classe_processual: None,
            assunto_processual: None,
            notes: Some(UNREADABLE_TEXT.to_owned()),
        })
    }

    /// Refuses a package whose sealed data no key opens: nothing is sent to a court on a guess.
    pub fn resolved_metadata(&self) -> laravel::Result<ResolvedPackageMetadata> {
        let sealed = self
            .sealed_metadata_encrypted
            .read(PACKAGES, self.id)
            .map_err(|_| laravel::abort_with(422, LOST_METADATA))?;
        if let Some(encrypted) = sealed {
            let meta: SealedFilingPackageMetadata = serde_json::from_str(encrypted).map_err(|_| laravel::abort(500))?;
            return Ok(ResolvedPackageMetadata {
                title: meta.title,
                cnj_number: meta.cnj_number,
                classe_processual: meta.classe_processual,
                assunto_processual: meta.assunto_processual,
                notes: meta.notes,
            });
        }
        Ok(ResolvedPackageMetadata {
            title: self.title.clone(),
            cnj_number: self.cnj_number.clone(),
            classe_processual: self.classe_processual.clone(),
            assunto_processual: self.assunto_processual.clone(),
            notes: self.notes.clone(),
        })
    }

    /// For the page: `Some` with the words of the fault when there is a number that no key opens. A rule reads
    /// [`FilingPackage::saved_protocol`].
    pub fn protocol_number_text(&self) -> Option<String> {
        self.protocol_number_encrypted.shown(PACKAGES, self.id)
    }

    /// The number of the court: `Err` when there is one that no key opens.
    pub fn saved_protocol(&self) -> Result<Option<&String>, Unreadable> {
        self.protocol_number_encrypted.read(PACKAGES, self.id)
    }

    pub fn secondary_protocol_text(&self) -> Option<String> {
        self.secondary_protocol_encrypted.shown(PACKAGES, self.id)
    }

    pub fn court_check_reason_text(&self) -> Option<String> {
        self.court_check_reason_encrypted.shown(PACKAGES, self.id)
    }
}

impl FilingPackageAttachment {
    /// The label for the court.
    pub fn resolved_label(&self) -> laravel::Result<String> {
        match self.sealed_label_encrypted.read(ATTACHMENTS, self.id) {
            Ok(sealed) => Ok(sealed.unwrap_or(&self.label).clone()),
            Err(_) => Err(laravel::abort_with(422, LOST_LABEL)),
        }
    }

    /// The label for a page.
    pub fn shown_label(&self) -> String {
        self.sealed_label_encrypted
            .shown(ATTACHMENTS, self.id)
            .unwrap_or_else(|| self.label.clone())
    }
}

pub fn petition_kind_label(kind: &str) -> &'static str {
    match kind {
        "peticao_inicial" => "Petição inicial",
        "contestacao" => "Contestação",
        "recurso" => "Recurso",
        "manifestacao" => "Manifestação",
        "cumprimento" => "Cumprimento de sentença",
        _ => "Outro",
    }
}

pub fn attachment_role_label(role: &str) -> &'static str {
    match role {
        "petition" => "Petição principal",
        "procuracao" => "Procuração",
        "evidence" => "Documento / Prova",
        "guia" => "Guia / Custas",
        _ => "Outro anexo",
    }
}

pub fn status_label(status: &str) -> &'static str {
    match status {
        STATUS_DRAFT => "Rascunho",
        STATUS_READY_FOR_CONFIRMATION => "Pronto para confirmação",
        STATUS_CONFIRMED => "Confirmado",
        STATUS_SUBMITTING => "Protocolando",
        STATUS_FILED => "Protocolado",
        STATUS_HANDOFF_REQUIRED => "Ação manual necessária",
        STATUS_CANCELLED => "Cancelado",
        _ => "Desconhecido",
    }
}
