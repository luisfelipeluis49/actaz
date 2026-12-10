use std::fmt::Write as _;

use laravel::crypt::Encrypted;
use laravel::db::{self, FromRow};
use laravel::time::ToSpan;
use laravel::time::civil::Date;
use serde::Serialize;

use crate::models::{Firm, record_activity};
use crate::services::channel_capture::{self, ExportedCaptureEntry};
use crate::services::vault::{self, NewDocument};
use crate::services::whatsapp::retention::{self as whatsapp_retention, ExportedWhatsappThread};

use super::record_event_in;
use super::zip;

pub const EXPORT_TTL_DAYS: i64 = 7;

#[derive(Serialize)]
pub struct ExportPackage {
    pub generated_at: i64,
    pub firm_name: String,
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

#[derive(Serialize, FromRow)]
pub struct ExportedContact {
    pub id: i64,
    pub name: String,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub contact_type: String,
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

#[derive(Serialize)]
pub struct ExportedPortal {
    pub access: Option<ExportedPortalAccess>,
    pub audit_logs: Vec<ExportedPortalAudit>,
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
    /// Outcome from the client's side (#71): enum key, date and amount in cents. No free text.
    pub outcome: Option<String>,
    pub outcome_at: Option<Date>,
    pub outcome_amount_cents: Option<i64>,
}

/// pt-BR label of a case outcome for the export text.
fn outcome_label(outcome: &str) -> &'static str {
    match outcome {
        "procedente" => "procedente",
        "parcialmente_procedente" => "parcialmente procedente",
        "improcedente" => "improcedente",
        "acordo" => "acordo",
        "desistencia" => "desistência",
        "extinto_sem_merito" => "extinto sem resolução do mérito",
        _ => "outro",
    }
}

/// Builds a firm-scoped LGPD portability/access package for a single contact.
/// Never includes sealed-case content, court credentials, other clients' data,
/// privileged notes, or lawyer work product, and never sends data to an LLM.
pub async fn build_contact_export_package(firm_id: i64, contact_id: i64) -> laravel::Result<ExportPackage> {
    let firm = Firm::query()
        .filter(Firm::id.eq(firm_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;

    let contact = db::query!(
        "SELECT id, name, email, phone, contact_type, source, subject, description,
                EXTRACT(EPOCH FROM privacy_acknowledged_at)::bigint AS privacy_acknowledged_at,
                legal_basis,
                EXTRACT(EPOCH FROM created_at)::bigint AS created_at
         FROM contacts
         WHERE firm_id = {firm_id} AND id = {contact_id} AND anonymized_at IS NULL"
    )
    .select_one_as::<ExportedContact>()
    .await?;

    let consents = db::query!(
        "SELECT purpose, status, channel,
                EXTRACT(EPOCH FROM recorded_at)::bigint AS recorded_at,
                EXTRACT(EPOCH FROM revoked_at)::bigint AS revoked_at,
                disposition
         FROM contact_consents
         WHERE firm_id = {firm_id} AND contact_id = {contact_id}
         ORDER BY recorded_at ASC, id ASC"
    )
    .select_as::<ExportedConsent>()
    .await?;

    let interaction_rows = db::query!(
        "SELECT channel, entry_point, summary,
                EXTRACT(EPOCH FROM occurred_at)::bigint AS occurred_at
         FROM contact_interactions
         WHERE firm_id = {firm_id} AND contact_id = {contact_id}
         ORDER BY occurred_at ASC, id ASC"
    )
    .select_as::<InteractionRow>()
    .await?;
    let interactions = interaction_rows
        .into_iter()
        .map(|r| ExportedInteraction {
            channel: r.channel,
            entry_point: r.entry_point,
            summary: r.summary.map(|s| s.as_str().to_string()),
            occurred_at: r.occurred_at,
        })
        .collect();

    let opportunities = db::query!(
        "SELECT id, title, practice_area, status, loss_reason,
                EXTRACT(EPOCH FROM created_at)::bigint AS created_at
         FROM opportunities
         WHERE firm_id = {firm_id} AND contact_id = {contact_id}
         ORDER BY created_at ASC, id ASC"
    )
    .select_as::<ExportedOpportunity>()
    .await?;

    let proposals = db::query!(
        "SELECT p.id, p.opportunity_id, p.version, p.status, p.currency,
                p.sent_on, p.valid_until, p.resolved_on,
                EXTRACT(EPOCH FROM p.created_at)::bigint AS created_at
         FROM proposals p
         JOIN opportunities o ON o.firm_id = p.firm_id AND o.id = p.opportunity_id
         WHERE o.firm_id = {firm_id} AND o.contact_id = {contact_id}
         ORDER BY p.created_at ASC, p.id ASC"
    )
    .select_as::<ExportedProposal>()
    .await?;

    let whatsapp = Box::pin(whatsapp_retention::export_for_contact(firm_id, contact_id)).await?;
    let channel_capture = Box::pin(channel_capture::export_for_contact(firm_id, contact_id)).await?;

    let portal_access = db::query!(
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

    let portal_audit_logs = db::query!(
        "SELECT action, legal_case_id,
                EXTRACT(EPOCH FROM created_at)::bigint AS created_at
         FROM portal_audit_logs
         WHERE firm_id = {firm_id} AND contact_id = {contact_id}
         ORDER BY created_at ASC, id ASC"
    )
    .select_as::<ExportedPortalAudit>()
    .await?;

    let req_rows = db::query!(
        "SELECT id, label_encrypted, expected_kind, status, portal_requested, portal_due_on,
                portal_instruction_encrypted, portal_client_message_encrypted
         FROM document_requirements
         WHERE firm_id = {firm_id} AND contact_id = {contact_id}
         ORDER BY id ASC"
    )
    .select_as::<DocumentRequirementRow>()
    .await?;
    let document_requirements = req_rows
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
        .collect();

    // Sealed cases (is_sealed = TRUE), and sigiloso/confidencial cases and documents are strictly excluded
    // (ADR 0063 amendment, consistent with process monitoring, ADR 0073).
    let vault_documents = db::query!(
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
    .await?;

    let document_generations = db::query!(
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
    .await?;

    // Sealed and confidential cases and court credentials are strictly excluded.
    let legal_cases = db::query!(
        "SELECT id, title, case_number, status, court, opened_on, closed_on,
                outcome, outcome_at, outcome_amount_cents
         FROM legal_cases
         WHERE firm_id = {firm_id} AND contact_id = {contact_id} AND is_sealed = FALSE
           AND confidentiality_level = 'normal'
         ORDER BY id ASC"
    )
    .select_as::<ExportedLegalCase>()
    .await?;

    let obligation_rows = db::query!(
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
    let obligations = obligation_rows
        .into_iter()
        .map(|r| ExportedObligation {
            kind: r.kind,
            title: r.title_encrypted.as_str().to_string(),
            notes: r.notes_encrypted.map(|n| n.as_str().to_string()),
            due_on: r.due_on,
            status: r.status,
        })
        .collect();

    let signatures = crate::services::signing::export_for_contact(firm_id, contact_id).await?;
    let process_movements = crate::services::process_monitoring::export_for_contact(firm_id, contact_id).await?;

    Ok(ExportPackage {
        generated_at: laravel::now().timestamp().as_second(),
        firm_name: firm.name,
        contact,
        consents,
        interactions,
        obligations,
        signatures,
        process_movements,
        opportunities,
        proposals,
        whatsapp,
        channel_capture,
        portal: ExportedPortal {
            access: portal_access,
            audit_logs: portal_audit_logs,
        },
        document_requirements,
        vault_documents,
        document_generations,
        legal_cases,
    })
}

pub fn render_readable_summary(pkg: &ExportPackage) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "RELATÓRIO DE DADOS PESSOAIS (LGPD — Art. 18)");
    let _ = writeln!(out, "Controlador: {}", pkg.firm_name);
    let _ = writeln!(out, "Gerado em (epoch UTC): {}", pkg.generated_at);
    let _ = writeln!(out);

    if let Some(c) = &pkg.contact {
        let _ = writeln!(out, "1. DADOS CADASTRAIS");
        let _ = writeln!(out, "Nome: {}", c.name);
        if let Some(email) = &c.email {
            let _ = writeln!(out, "E-mail: {email}");
        }
        if let Some(phone) = &c.phone {
            let _ = writeln!(out, "Telefone: {phone}");
        }
        let _ = writeln!(out, "Categoria: {} | Origem: {}", c.contact_type, c.source);
        if let Some(subject) = &c.subject {
            let _ = writeln!(out, "Assunto inicial: {subject}");
        }
        let _ = writeln!(out);
    }

    let _ = writeln!(out, "2. CONSENTIMENTOS REGISTRADOS: {}", pkg.consents.len());
    for consent in &pkg.consents {
        let _ = writeln!(
            out,
            "- Finalidade: {} | Status: {} | Canal: {}",
            consent.purpose, consent.status, consent.channel
        );
    }
    let _ = writeln!(out);

    let _ = writeln!(out, "3. INTERAÇÕES: {}", pkg.interactions.len());
    let _ = writeln!(out, "4. OPORTUNIDADES: {}", pkg.opportunities.len());
    let _ = writeln!(out, "5. PROPOSTAS: {}", pkg.proposals.len());
    let _ = writeln!(out, "6. CONVERSAS NO WHATSAPP: {}", pkg.whatsapp.len());
    let _ = writeln!(out, "7. ENTRADAS DE CAPTURA: {}", pkg.channel_capture.len());
    let _ = writeln!(
        out,
        "8. PORTAL DO CLIENTE: {} registros de auditoria",
        pkg.portal.audit_logs.len()
    );
    let _ = writeln!(out, "9. DOCUMENTOS EXIGIDOS: {}", pkg.document_requirements.len());
    let _ = writeln!(
        out,
        "10. DOCUMENTOS NO COFRE (METADADOS): {}",
        pkg.vault_documents.len()
    );
    let _ = writeln!(out, "11. PROCESSOS NÃO SIGILOSOS: {}", pkg.legal_cases.len());
    for lc in &pkg.legal_cases {
        let number = lc.case_number.as_deref().unwrap_or("sem número CNJ");
        let outcome = lc
            .outcome
            .as_deref()
            .map_or_else(String::new, |value| format!(" — desfecho: {}", outcome_label(value)));
        let _ = writeln!(out, "- {} ({number}) — status: {}{outcome}", lc.title, lc.status);
    }
    let _ = writeln!(out, "12. VENCIMENTOS E OBRIGAÇÕES: {}", pkg.obligations.len());
    for ob in &pkg.obligations {
        let _ = writeln!(out, "- {} — vence em {} — status: {}", ob.title, ob.due_on, ob.status);
    }
    let _ = writeln!(out, "13. ASSINATURAS ELETRÔNICAS: {}", pkg.signatures.len());
    for sig in &pkg.signatures {
        let signed = sig.signed_at.as_deref().unwrap_or("não assinado");
        let _ = writeln!(
            out,
            "- status do pedido: {} — signatário: {} — assinado em: {signed}",
            sig.request_status, sig.signer_status
        );
    }
    let _ = writeln!(
        out,
        "14. ANDAMENTOS DE PROCESSOS MONITORADOS: {}",
        pkg.process_movements.len()
    );
    for movement in &pkg.process_movements {
        let _ = writeln!(out, "- {} — {}", movement.occurred_at, movement.description);
    }
    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "Observação: Processos em segredo de justiça, credenciais de tribunais, notas internas privilegiadas e dados de terceiros não integram este arquivo."
    );

    out
}

pub fn build_export_zip(pkg: &ExportPackage) -> laravel::Result<Vec<u8>> {
    let json_bytes = serde_json::to_vec_pretty(pkg).map_err(|_| laravel::abort(500))?;
    let summary_text = render_readable_summary(pkg);
    zip::build_zip(&[
        ("dados-titular.json", &json_bytes),
        ("resumo-titular.txt", summary_text.as_bytes()),
    ])
    .map_err(|_| laravel::abort(500))
}

/// Atomically claims and executes the background export job for a `data_subject_requests` row.
/// Idempotent and retry-safe; never sends export content to an LLM.
pub async fn process_export_job(firm_id: i64, request_id: i64) -> laravel::Result<()> {
    let claimed_contact: Option<Option<i64>> = db::transaction(async |tx| {
        let row = tx
            .query(
                "UPDATE data_subject_requests
                 SET export_status = 'processing',
                     export_claimed_at = now(),
                     export_error_code = NULL,
                     updated_at = now()
                 WHERE firm_id = $1 AND id = $2
                   AND request_type IN ('acesso', 'portabilidade')
                   AND export_status IN ('pending', 'failed')
                   AND status NOT IN ('cancelada', 'negada')
                 RETURNING contact_id",
            )
            .bind(firm_id)
            .bind(request_id)
            .select_one_as::<(Option<i64>,)>()
            .await?;
        Ok(row.map(|(cid,)| cid))
    })
    .await?;

    let Some(maybe_contact_id) = claimed_contact else {
        return Ok(());
    };

    let Some(contact_id) = maybe_contact_id else {
        db::transaction(async |tx| {
            tx.query(
                "UPDATE data_subject_requests
                 SET export_status = 'failed',
                     export_error_code = 'contact_erased',
                     revision = revision + 1,
                     updated_at = now()
                 WHERE firm_id = $1 AND id = $2",
            )
            .bind(firm_id)
            .bind(request_id)
            .update()
            .await?;
            record_event_in(
                tx,
                firm_id,
                request_id,
                None,
                "system",
                "export_failed",
                None,
                None,
                None,
            )
            .await
        })
        .await?;
        return Ok(());
    };

    let build_result = async {
        let pkg = Box::pin(build_contact_export_package(firm_id, contact_id)).await?;
        let zip_bytes = build_export_zip(&pkg)?;
        let title = format!("Exportação LGPD #{request_id}");
        vault::store_export_zip(
            firm_id,
            NewDocument {
                title: &title,
                kind: "other",
                legal_case_id: None,
                contact_id: Some(contact_id),
                uploaded_by_id: None,
                retention_obligation: false,
                source_filing_proof_id: None,
                record_upload: false,
            },
            zip_bytes,
        )
        .await
    }
    .await;

    match build_result {
        Ok(doc) => {
            let expires_at = laravel::now()
                .checked_add(EXPORT_TTL_DAYS.days())
                .map_err(|_| laravel::abort(500))?;
            db::transaction(async |tx| {
                tx.query(
                    "UPDATE data_subject_requests
                     SET export_vault_document_id = $3,
                         export_status = 'ready',
                         export_expires_at = $4,
                         export_error_code = NULL,
                         revision = revision + 1,
                         updated_at = now()
                     WHERE firm_id = $1 AND id = $2",
                )
                .bind(firm_id)
                .bind(request_id)
                .bind(doc.id)
                .bind(expires_at)
                .update()
                .await?;
                record_event_in(
                    tx,
                    firm_id,
                    request_id,
                    None,
                    "system",
                    "export_ready",
                    None,
                    None,
                    None,
                )
                .await
            })
            .await?;
            record_activity(
                Some(firm_id),
                None,
                "lgpd.export.generated",
                Some("data_subject_request"),
                Some(request_id),
                serde_json::json!({ "vault_document_id": doc.id }),
            )
            .await?;
            Ok(())
        }
        Err(err) => {
            db::transaction(async |tx| {
                tx.query(
                    "UPDATE data_subject_requests
                     SET export_status = 'failed',
                         export_error_code = 'export_generation_failed',
                         revision = revision + 1,
                         updated_at = now()
                     WHERE firm_id = $1 AND id = $2",
                )
                .bind(firm_id)
                .bind(request_id)
                .update()
                .await?;
                record_event_in(
                    tx,
                    firm_id,
                    request_id,
                    None,
                    "system",
                    "export_failed",
                    None,
                    None,
                    None,
                )
                .await
            })
            .await?;
            Err(err)
        }
    }
}
