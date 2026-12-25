use laravel::db::FromRow;
use laravel::time::civil::Date;
use serde::Serialize;

use super::filings::ExportedCourtFiling;
use super::personal::PersonalRecords;
use crate::services::channel_capture::ExportedCaptureEntry;
use crate::services::whatsapp::retention::ExportedWhatsappThread;

#[derive(Serialize)]
pub struct ExportPackage {
    pub generated_at: i64,
    pub firm_name: String,
    /// That records under restricted access may exist and are not in this copy (#519).
    pub restricted_records_notice: &'static str,
    pub contact: Option<ExportedContact>,
    pub consents: Vec<ExportedConsent>,
    pub interactions: Vec<ExportedInteraction>,
    pub opportunities: Vec<ExportedOpportunity>,
    pub proposals: Vec<ExportedProposal>,
    pub whatsapp: Vec<ExportedWhatsappThread>,
    pub channel_capture: Vec<ExportedCaptureEntry>,
    pub portal: ExportedPortal,
    pub document_requirements: Vec<ExportedDocumentRequirement>,
    pub vault_documents: Vec<ExportedVaultDocument>,
    pub document_generations: Vec<ExportedDocumentGeneration>,
    pub legal_cases: Vec<ExportedLegalCase>,
    pub obligations: Vec<ExportedObligation>,
    pub signatures: Vec<crate::services::signing::ExportedSignature>,
    pub process_movements: Vec<crate::services::process_monitoring::ExportedMovement>,
    pub watchlist_hits: Vec<crate::services::publications::watchlist::lifecycle::ExportedWatchlistHit>,
    pub case_act_explanations: Vec<crate::services::case_act_explanations::ExportedCaseActExplanation>,
    pub nfse_documents: Vec<ExportedNfseDocument>,
    pub court_filings: Vec<ExportedCourtFiling>,
    /// Billing address and personal-use answer kept for the client's tax notes.
    pub nfse_client_details: Option<crate::services::nfse::ClientDetails>,
    #[serde(flatten)]
    pub personal: PersonalRecords,
}

/// Electronic service tax notes (NFS-e) linked to the contact's invoices, without the XML (#439, L3).
#[derive(Serialize)]
pub struct ExportedNfseDocument {
    pub id: i64,
    pub invoice_id: i64,
    pub environment: String,
    pub status: String,
    pub nfse_number: Option<String>,
    pub issued_at: Option<i64>,
    pub created_at: i64,
    /// Written by the firm when it cancelled the note or closed the attempt; it can mention the client (#459).
    pub ending_reason: Option<String>,
}

/// An expiration or obligation record linked to the contact (#68, ADR 0067). Decrypted for the data subject's export.
#[derive(Serialize)]
pub struct ExportedObligation {
    pub kind: String,
    pub title: String,
    pub notes: Option<String>,
    pub due_on: String,
    pub status: String,
}

/// Draft generation metadata. Field values are excluded: they are re-derivable from the Vault file, which the
/// export never includes, and sealed or sigiloso cases are excluded entirely.
#[derive(Serialize, FromRow)]
pub struct ExportedDocumentGeneration {
    pub id: i64,
    pub template_name: String,
    pub template_version: i32,
    pub vault_document_id: Option<i64>,
    pub created_at: i64,
}

#[derive(Serialize)]
pub struct ExportedContact {
    pub id: i64,
    pub name: String,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub contact_person: Option<String>,
    pub contact_type: String,
    pub is_company: bool,
    pub is_simples_nacional: Option<bool>,
    pub source: String,
    pub subject: Option<String>,
    pub description: Option<String>,
    pub privacy_acknowledged_at: Option<i64>,
    pub legal_basis: Option<String>,
    pub created_at: i64,
}

#[derive(Serialize, FromRow)]
pub struct ExportedConsent {
    pub purpose: String,
    pub status: String,
    pub channel: String,
    pub recorded_at: i64,
    pub revoked_at: Option<i64>,
    pub disposition: Option<String>,
}

#[derive(Serialize)]
pub struct ExportedInteraction {
    pub channel: Option<String>,
    pub entry_point: Option<String>,
    pub summary: Option<String>,
    pub occurred_at: i64,
}

#[derive(Serialize, FromRow)]
pub struct ExportedOpportunity {
    pub id: i64,
    pub title: String,
    pub practice_area: Option<String>,
    pub status: String,
    pub loss_reason: Option<String>,
    pub created_at: i64,
}

#[derive(Serialize, FromRow)]
pub struct ExportedProposal {
    pub id: i64,
    pub opportunity_id: i64,
    pub version: i32,
    pub status: String,
    pub currency: String,
    pub sent_on: Option<Date>,
    pub valid_until: Option<Date>,
    pub resolved_on: Option<Date>,
    pub created_at: i64,
}

#[derive(Serialize, FromRow)]
pub struct ExportedPortalAccess {
    pub status: String,
    pub invited_at: Option<i64>,
    pub activated_at: Option<i64>,
    pub revoked_at: Option<i64>,
    pub last_login_at: Option<i64>,
    pub legal_basis: String,
}

#[derive(Serialize, FromRow)]
pub struct ExportedPortalAudit {
    pub action: String,
    pub legal_case_id: Option<i64>,
    pub created_at: i64,
}

/// A document of the firm that is released to the client in the portal. The name is the one they read there.
#[derive(Serialize)]
pub struct ExportedPortalDocument {
    pub name: String,
    pub legal_case_id: i64,
    pub released_at: i64,
}

/// An invoice as the client's list in the portal shows it.
#[derive(Serialize)]
pub struct ExportedPortalInvoice {
    pub number: Option<String>,
    pub issued_on: Option<String>,
    pub due_on: Option<String>,
    pub net_cents: String,
    pub state: &'static str,
}

#[derive(Serialize)]
pub struct ExportedPortal {
    pub access: Option<ExportedPortalAccess>,
    pub audit_logs: Vec<ExportedPortalAudit>,
    pub documents: Vec<ExportedPortalDocument>,
    pub invoices: Vec<ExportedPortalInvoice>,
}

#[derive(Serialize)]
pub struct ExportedDocumentRequirement {
    pub id: i64,
    pub label: String,
    pub expected_kind: String,
    pub status: String,
    pub portal_requested: bool,
    pub portal_due_on: Option<Date>,
    pub portal_instruction: Option<String>,
    pub portal_client_message: Option<String>,
}

#[derive(Serialize, FromRow)]
pub struct ExportedVaultDocument {
    pub id: i64,
    pub kind: String,
    pub lifecycle_state: String,
    pub current_version_number: i32,
    pub document_origin: String,
    pub digitized_at: Option<Date>,
    pub digitization_document_type: Option<String>,
    pub retention_ends_on: Option<Date>,
    pub sha256: String,
    pub created_at: i64,
}

#[derive(Serialize, FromRow)]
pub struct ExportedLegalCase {
    pub id: i64,
    pub title: String,
    pub case_number: Option<String>,
    pub status: String,
    pub court: Option<String>,
    pub opened_on: Option<Date>,
    pub closed_on: Option<Date>,
    /// Client's side (polo) on the case (#198): enum key, no free text.
    pub client_polo: Option<String>,
    /// Outcome from the client's side (#71): enum key, date and amount in cents. No free text.
    pub outcome: Option<String>,
    pub outcome_at: Option<Date>,
    pub outcome_amount_cents: Option<i64>,
}
