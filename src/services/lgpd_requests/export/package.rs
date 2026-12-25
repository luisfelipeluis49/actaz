use laravel::crypt::Encrypted;
use laravel::db::{self, FromRow};
use laravel::time::civil::Date;

use crate::models::Firm;
use crate::services::channel_capture;
use crate::services::whatsapp::retention::{self as whatsapp_retention};
use crate::support::lenient_encrypted::{LenientEncrypted, Unreadable};

use super::filings::load_court_filings;
use super::personal::load_personal_records;
use super::restricted::RESTRICTED_RECORDS_NOTICE;
use super::types::{
    ExportPackage, ExportedConsent, ExportedContact, ExportedDocumentGeneration, ExportedDocumentRequirement,
    ExportedInteraction, ExportedLegalCase, ExportedNfseDocument, ExportedObligation, ExportedOpportunity,
    ExportedPortal, ExportedPortalAccess, ExportedPortalAudit, ExportedProposal, ExportedVaultDocument,
};

#[derive(FromRow)]
struct ExportedObligationRow {
    kind: String,
    title_encrypted: Encrypted<String>,
    notes_encrypted: Option<Encrypted<String>>,
    due_on: String,
    status: String,
}

#[derive(FromRow)]
struct InteractionRow {
    channel: Option<String>,
    entry_point: Option<String>,
    summary: Option<Encrypted<String>>,
    occurred_at: i64,
}

#[derive(FromRow)]
struct DocumentRequirementRow {
    id: i64,
    label_encrypted: Encrypted<String>,
    expected_kind: String,
    status: String,
    portal_requested: bool,
    portal_due_on: Option<Date>,
    portal_instruction_encrypted: Option<Encrypted<String>>,
    portal_client_message_encrypted: Option<Encrypted<String>>,
}

/// Builds a firm-scoped LGPD portability/access package for a single contact.
/// Never includes sealed-case content, court credentials, other clients' data,
/// privileged notes, or lawyer work product, and never sends data to an LLM. The one text of the firm in it is the
/// reason written when a doubtful court filing was discarded (see `filings.rs`).
pub async fn build_contact_export_package(firm_id: i64, contact_id: i64) -> laravel::Result<ExportPackage> {
    let firm = load_firm(firm_id).await?;
    let (contact, consents, interactions, opportunities, proposals) = load_crm_exports(firm_id, contact_id).await?;
    let whatsapp = Box::pin(whatsapp_retention::export_for_contact(firm_id, contact_id)).await?;
    let channel_capture = Box::pin(channel_capture::export_for_contact(firm_id, contact_id)).await?;
    let (portal, document_requirements, vault_documents, document_generations, legal_cases, obligations) =
        load_case_and_vault_exports(firm_id, contact_id).await?;
    let (signatures, process_movements, watchlist_hits, case_act_explanations, nfse_documents) =
        load_external_law_exports(firm_id, contact_id).await?;
    let court_filings = load_court_filings(firm_id, contact_id).await?;
    let nfse_client_details = crate::services::nfse::export_client_details(firm_id, contact_id).await?;
    let personal = load_personal_records(firm_id, contact_id).await?;

    Ok(ExportPackage {
        generated_at: laravel::now().timestamp().as_second(),
        firm_name: firm.name,
        restricted_records_notice: RESTRICTED_RECORDS_NOTICE,
        contact,
        consents,
        interactions,
        obligations,
        signatures,
        process_movements,
        watchlist_hits,
        case_act_explanations,
        nfse_documents,
        court_filings,
        nfse_client_details,
        opportunities,
        proposals,
        whatsapp,
        channel_capture,
        portal,
        document_requirements,
        vault_documents,
        document_generations,
        legal_cases,
        personal,
    })
}

#[allow(clippy::type_complexity)]
async fn load_crm_exports(
    firm_id: i64,
    contact_id: i64,
) -> laravel::Result<(
    Option<ExportedContact>,
    Vec<ExportedConsent>,
    Vec<ExportedInteraction>,
    Vec<ExportedOpportunity>,
    Vec<ExportedProposal>,
)> {
    Ok((
        load_contact(firm_id, contact_id).await?,
        load_consents(firm_id, contact_id).await?,
        load_interactions(firm_id, contact_id).await?,
        load_opportunities(firm_id, contact_id).await?,
        load_proposals(firm_id, contact_id).await?,
    ))
}

#[allow(clippy::type_complexity)]
async fn load_case_and_vault_exports(
    firm_id: i64,
    contact_id: i64,
) -> laravel::Result<(
    ExportedPortal,
    Vec<ExportedDocumentRequirement>,
    Vec<ExportedVaultDocument>,
    Vec<ExportedDocumentGeneration>,
    Vec<ExportedLegalCase>,
    Vec<ExportedObligation>,
)> {
    Ok((
        load_portal(firm_id, contact_id).await?,
        load_document_requirements(firm_id, contact_id).await?,
        load_vault_documents(firm_id, contact_id).await?,
        load_document_generations(firm_id, contact_id).await?,
        load_legal_cases(firm_id, contact_id).await?,
        load_obligations(firm_id, contact_id).await?,
    ))
}

#[allow(clippy::type_complexity)]
async fn load_external_law_exports(
    firm_id: i64,
    contact_id: i64,
) -> laravel::Result<(
    Vec<crate::services::signing::ExportedSignature>,
    Vec<crate::services::process_monitoring::ExportedMovement>,
    Vec<crate::services::publications::watchlist::lifecycle::ExportedWatchlistHit>,
    Vec<crate::services::case_act_explanations::ExportedCaseActExplanation>,
    Vec<ExportedNfseDocument>,
)> {
    let signatures = crate::services::signing::export_for_contact(firm_id, contact_id).await?;
    let process_movements = crate::services::process_monitoring::export_for_contact(firm_id, contact_id).await?;
    let watchlist_hits =
        crate::services::publications::watchlist::lifecycle::export_for_contact(firm_id, contact_id).await?;
    let case_act_explanations = crate::services::case_act_explanations::export_for_contact(firm_id, contact_id).await?;
    let nfse_documents = load_nfse_documents(firm_id, contact_id).await?;
    Ok((
        signatures,
        process_movements,
        watchlist_hits,
        case_act_explanations,
        nfse_documents,
    ))
}

#[derive(FromRow)]
struct NfseDocumentRow {
    id: i64,
    invoice_id: i64,
    environment: String,
    status: String,
    nfse_number: Option<String>,
    issued_at: Option<i64>,
    created_at: i64,
    cancellation_reason_encrypted: Option<Encrypted<String>>,
}

async fn load_nfse_documents(firm_id: i64, contact_id: i64) -> laravel::Result<Vec<ExportedNfseDocument>> {
    let rows = db::query!(
        "SELECT d.id, d.invoice_id, d.environment, d.status, d.nfse_number,
                EXTRACT(EPOCH FROM d.issued_at)::bigint AS issued_at,
                EXTRACT(EPOCH FROM d.created_at)::bigint AS created_at,
                d.cancellation_reason_encrypted
         FROM nfse_documents d
         JOIN invoices i ON i.firm_id = d.firm_id AND i.id = d.invoice_id
         WHERE d.firm_id = {firm_id} AND i.client_contact_id = {contact_id}
         ORDER BY d.created_at ASC, d.id ASC"
    )
    .select_as::<NfseDocumentRow>()
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| ExportedNfseDocument {
            id: row.id,
            invoice_id: row.invoice_id,
            environment: row.environment,
            status: row.status,
            nfse_number: row.nfse_number,
            issued_at: row.issued_at,
            created_at: row.created_at,
            ending_reason: row
                .cancellation_reason_encrypted
                .map(|reason| reason.as_str().to_owned()),
        })
        .collect())
}

async fn load_firm(firm_id: i64) -> laravel::Result<Firm> {
    let firm = Firm::query()
        .filter(Firm::id.eq(firm_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    Ok(firm)
}

/// In the copy of the person, in the place of a text of theirs that no key opens (#519).
const NOT_READABLE: &str = "Este dado está guardado, mas não pôde ser lido.";

#[derive(FromRow)]
struct ContactRow {
    id: i64,
    name: String,
    email: Option<String>,
    phone: Option<String>,
    contact_type: String,
    is_company: bool,
    contact_person: Option<String>,
    is_simples_nacional: Option<bool>,
    source: String,
    subject: LenientEncrypted<String>,
    description: LenientEncrypted<String>,
    privacy_acknowledged_at: Option<i64>,
    legal_basis: Option<String>,
    created_at: i64,
}

impl From<ContactRow> for ExportedContact {
    fn from(row: ContactRow) -> Self {
        let opened = |value: &LenientEncrypted<String>| match value.read("contacts", row.id) {
            Ok(text) => text.cloned(),
            Err(Unreadable) => Some(NOT_READABLE.to_owned()),
        };
        let (subject, description) = (opened(&row.subject), opened(&row.description));
        Self {
            id: row.id,
            name: row.name,
            email: row.email,
            phone: row.phone,
            contact_type: row.contact_type,
            is_company: row.is_company,
            contact_person: row.contact_person,
            is_simples_nacional: row.is_simples_nacional,
            source: row.source,
            subject,
            description,
            privacy_acknowledged_at: row.privacy_acknowledged_at,
            legal_basis: row.legal_basis,
            created_at: row.created_at,
        }
    }
}

async fn load_contact(firm_id: i64, contact_id: i64) -> laravel::Result<Option<ExportedContact>> {
    let row = db::query!(
        "SELECT id, name, email, phone, contact_person, contact_type, is_company, is_simples_nacional, source, subject, description,
                EXTRACT(EPOCH FROM privacy_acknowledged_at)::bigint AS privacy_acknowledged_at,
                legal_basis,
                EXTRACT(EPOCH FROM created_at)::bigint AS created_at
         FROM contacts
         WHERE firm_id = {firm_id} AND id = {contact_id} AND anonymized_at IS NULL"
    )
    .select_one_as::<ContactRow>()
    .await?;
    Ok(row.map(ExportedContact::from))
}

async fn load_consents(firm_id: i64, contact_id: i64) -> laravel::Result<Vec<ExportedConsent>> {
    db::query!(
        "SELECT purpose, status, channel,
                EXTRACT(EPOCH FROM recorded_at)::bigint AS recorded_at,
                EXTRACT(EPOCH FROM revoked_at)::bigint AS revoked_at,
                disposition
         FROM contact_consents
         WHERE firm_id = {firm_id} AND contact_id = {contact_id}
         ORDER BY recorded_at ASC, id ASC"
    )
    .select_as::<ExportedConsent>()
    .await
}

async fn load_interactions(firm_id: i64, contact_id: i64) -> laravel::Result<Vec<ExportedInteraction>> {
    let rows = db::query!(
        "SELECT channel, entry_point, summary,
                EXTRACT(EPOCH FROM occurred_at)::bigint AS occurred_at
         FROM contact_interactions
         WHERE firm_id = {firm_id} AND contact_id = {contact_id}
         ORDER BY occurred_at ASC, id ASC"
    )
    .select_as::<InteractionRow>()
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| ExportedInteraction {
            channel: r.channel,
            entry_point: r.entry_point,
            summary: r.summary.map(|s| s.as_str().to_string()),
            occurred_at: r.occurred_at,
        })
        .collect())
}

async fn load_opportunities(firm_id: i64, contact_id: i64) -> laravel::Result<Vec<ExportedOpportunity>> {
    db::query!(
        "SELECT id, title, practice_area, status, loss_reason,
                EXTRACT(EPOCH FROM created_at)::bigint AS created_at
         FROM opportunities
         WHERE firm_id = {firm_id} AND contact_id = {contact_id}
         ORDER BY created_at ASC, id ASC"
    )
    .select_as::<ExportedOpportunity>()
    .await
}

async fn load_proposals(firm_id: i64, contact_id: i64) -> laravel::Result<Vec<ExportedProposal>> {
    db::query!(
        "SELECT p.id, p.opportunity_id, p.version, p.status, p.currency,
                p.sent_on, p.valid_until, p.resolved_on,
                EXTRACT(EPOCH FROM p.created_at)::bigint AS created_at
         FROM proposals p
         JOIN opportunities o ON o.firm_id = p.firm_id AND o.id = p.opportunity_id
         WHERE o.firm_id = {firm_id} AND o.contact_id = {contact_id}
         ORDER BY p.created_at ASC, p.id ASC"
    )
    .select_as::<ExportedProposal>()
    .await
}

async fn load_portal(firm_id: i64, contact_id: i64) -> laravel::Result<ExportedPortal> {
    let access = db::query!(
        "SELECT status,
                EXTRACT(EPOCH FROM invited_at)::bigint AS invited_at,
                EXTRACT(EPOCH FROM activated_at)::bigint AS activated_at,
                EXTRACT(EPOCH FROM revoked_at)::bigint AS revoked_at,
                EXTRACT(EPOCH FROM last_login_at)::bigint AS last_login_at,
                legal_basis
         FROM portal_accesses
         WHERE firm_id = {firm_id} AND contact_id = {contact_id}"
    )
    .select_one_as::<ExportedPortalAccess>()
    .await?;

    let audit_logs = db::query!(
        "SELECT action, legal_case_id,
                EXTRACT(EPOCH FROM created_at)::bigint AS created_at
         FROM portal_audit_logs
         WHERE firm_id = {firm_id} AND contact_id = {contact_id}
         ORDER BY created_at ASC, id ASC"
    )
    .select_as::<ExportedPortalAudit>()
    .await?;

    Ok(ExportedPortal { access, audit_logs })
}

async fn load_document_requirements(
    firm_id: i64,
    contact_id: i64,
) -> laravel::Result<Vec<ExportedDocumentRequirement>> {
    let rows = db::query!(
        "SELECT r.id, r.label_encrypted, r.expected_kind, r.status, r.portal_requested, r.portal_due_on,
                r.portal_instruction_encrypted, r.portal_client_message_encrypted
         FROM document_requirements r
         JOIN legal_cases lc ON lc.firm_id = r.firm_id AND lc.id = r.legal_case_id
         WHERE r.firm_id = {firm_id} AND r.contact_id = {contact_id}
           AND lc.is_sealed = FALSE AND lc.strict_seal = FALSE AND lc.confidentiality_level <> 'sigiloso'
         ORDER BY r.id ASC"
    )
    .select_as::<DocumentRequirementRow>()
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| ExportedDocumentRequirement {
            id: r.id,
            label: r.label_encrypted.as_str().to_string(),
            expected_kind: r.expected_kind,
            status: r.status,
            portal_requested: r.portal_requested,
            portal_due_on: r.portal_due_on,
            portal_instruction: r.portal_instruction_encrypted.map(|v| v.as_str().to_string()),
            portal_client_message: r.portal_client_message_encrypted.map(|v| v.as_str().to_string()),
        })
        .collect())
}

// Sealed cases (is_sealed = TRUE), and sigiloso/confidencial cases and documents are strictly excluded
// (ADR 0063 amendment, consistent with process monitoring, ADR 0073).
async fn load_vault_documents(firm_id: i64, contact_id: i64) -> laravel::Result<Vec<ExportedVaultDocument>> {
    db::query!(
        "SELECT d.id, d.kind, d.lifecycle_state, d.current_version_number,
                d.document_origin, d.digitized_at, d.digitization_document_type,
                d.retention_ends_on, d.sha256,
                EXTRACT(EPOCH FROM d.created_at)::bigint AS created_at
         FROM vault_documents d
         LEFT JOIN legal_cases lc ON lc.firm_id = d.firm_id AND lc.id = d.legal_case_id
         WHERE d.firm_id = {firm_id} AND d.contact_id = {contact_id}
           AND d.erased_at IS NULL AND d.deleted_at IS NULL
           AND d.confidentiality_level = 'normal'
           AND (d.legal_case_id IS NULL OR (lc.is_sealed = FALSE AND lc.confidentiality_level = 'normal'))
         ORDER BY d.id ASC"
    )
    .select_as::<ExportedVaultDocument>()
    .await
}

async fn load_document_generations(firm_id: i64, contact_id: i64) -> laravel::Result<Vec<ExportedDocumentGeneration>> {
    db::query!(
        "SELECT g.id, t.name AS template_name, v.version_number AS template_version,
                g.vault_document_id, EXTRACT(EPOCH FROM g.created_at)::bigint AS created_at
         FROM document_generations g
         JOIN document_templates t ON t.firm_id = g.firm_id AND t.id = g.template_id
         JOIN document_template_versions v ON v.firm_id = g.firm_id AND v.id = g.template_version_id
         LEFT JOIN legal_cases lc ON lc.firm_id = g.firm_id AND lc.id = g.legal_case_id
         WHERE g.firm_id = {firm_id} AND g.contact_id = {contact_id}
           AND (g.legal_case_id IS NULL OR (lc.is_sealed = FALSE AND lc.confidentiality_level = 'normal'))
         ORDER BY g.id ASC"
    )
    .select_as::<ExportedDocumentGeneration>()
    .await
}

// Sealed and confidential cases and court credentials are strictly excluded.
async fn load_legal_cases(firm_id: i64, contact_id: i64) -> laravel::Result<Vec<ExportedLegalCase>> {
    db::query!(
        "SELECT id, title, case_number, status, court, opened_on, closed_on,
                client_polo, outcome, outcome_at, outcome_amount_cents
         FROM legal_cases
         WHERE firm_id = {firm_id} AND contact_id = {contact_id} AND is_sealed = FALSE
           AND confidentiality_level = 'normal'
         ORDER BY id ASC"
    )
    .select_as::<ExportedLegalCase>()
    .await
}

async fn load_obligations(firm_id: i64, contact_id: i64) -> laravel::Result<Vec<ExportedObligation>> {
    let rows = db::query!(
        "SELECT o.kind, o.title_encrypted, o.notes_encrypted, o.due_on::text AS due_on, o.status
         FROM document_obligations o
         LEFT JOIN legal_cases lc ON lc.firm_id = o.firm_id AND lc.id = o.legal_case_id
         LEFT JOIN vault_documents vd ON vd.firm_id = o.firm_id AND vd.id = o.vault_document_id
         WHERE o.firm_id = {firm_id} AND o.contact_id = {contact_id}
           AND (o.legal_case_id IS NULL OR (lc.is_sealed = FALSE AND lc.confidentiality_level = 'normal'))
           AND (o.vault_document_id IS NULL OR vd.confidentiality_level = 'normal')
         ORDER BY o.due_on ASC, o.id ASC"
    )
    .select_as::<ExportedObligationRow>()
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| ExportedObligation {
            kind: r.kind,
            title: r.title_encrypted.as_str().to_string(),
            notes: r.notes_encrypted.map(|n| n.as_str().to_string()),
            due_on: r.due_on,
            status: r.status,
        })
        .collect())
}
