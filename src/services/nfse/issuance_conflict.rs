//! Administrator-only identity conflict closure (`incerta` + `CONFLITO_NOTA` -> `encerrada_conflito`)
//! with explicit `confirm_not_ours` guard, stored-XML ownership re-verification, and audit metadata (#2, M3).

use laravel::crypt::{self, Encrypted};
use laravel::db::{self, Transaction};
use serde_json::json;

use crate::models::deadline_workflow::invalid;
use crate::models::{Firm, FirmPolicy, User, record_activity};

use super::contract::ExpectedNoteIdentity;
use super::issuance_finalize::finalize_authorized;
use super::preview::{NfseDocumentSummary, load_doc_summary_by_id};
use super::provider::{AuthorizedNote, NfseProvider};

#[derive(db::FromRow)]
struct ConflictDocRow {
    id: i64,
    provider: String,
    environment: String,
    dps_id: String,
    issuer_cnpj: String,
    taker_document_encrypted: Option<Encrypted<String>>,
    service_gross_cents: i64,
    dps_xml_encrypted: Option<Encrypted<String>>,
    access_key: Option<String>,
    nfse_number: Option<String>,
    issued_at: Option<laravel::time::Timestamp>,
    authorized_xml_encrypted: Option<Encrypted<String>>,
    revision: i64,
}

/// Closes an `incerta` + `CONFLITO_NOTA` attempt in terminal state `encerrada_conflito` (outside
/// the active unique index) only after confirming:
/// 1. Actor is a firm administrator (403 otherwise);
/// 2. `confirm_not_ours` is explicitly `true` (422 on `confirm_not_ours` otherwise);
/// 3. `reason_text` has 15..=255 characters;
/// 4. Stored XML is present and parseable (otherwise refuses normal conflict closure);
/// 5. Stored XML does NOT match our DPS id, issuer, taker, and amount (if it DOES match,
///    refuses conflict closure and finalizes the note as `autorizada` instead).
pub async fn resolve_identity_conflict(
    firm: &Firm,
    invoice_id: i64,
    reason_text: &str,
    confirm_not_ours: bool,
    actor: &User,
) -> laravel::Result<NfseDocumentSummary> {
    validate_conflict_inputs(firm, actor, reason_text, confirm_not_ours).await?;
    let doc = load_conflict_doc(firm.id, invoice_id).await?;
    let provider = super::resolve_provider_by_code(firm.id, &doc.provider)
        .ok_or_else(|| invalid("nfse", "O provedor original desta NFS-e não está disponível."))?;
    verify_stored_xml_is_foreign(firm.id, invoice_id, actor.id, &doc, provider.as_ref()).await?;
    let enc_reason = crypt::encrypt_string(reason_text.trim())?;
    let guidance = provider.texts().conflict_closed_guidance;
    close_conflict_row_tx(firm.id, invoice_id, &doc, actor.id, &enc_reason, guidance).await?;
    record_conflict_closed_audit(firm.id, invoice_id, actor.id, &doc).await;
    load_doc_summary_by_id(firm.id, doc.id)
        .await?
        .ok_or_else(|| laravel::abort(500))
}

async fn validate_conflict_inputs(
    firm: &Firm,
    actor: &User,
    reason_text: &str,
    confirm_not_ours: bool,
) -> laravel::Result<()> {
    if !FirmPolicy::manage_site_identity(actor, firm).await {
        return Err(laravel::abort_with(
            403,
            "Apenas administradores do escritório podem encerrar uma tentativa em conflito de identidade.",
        ));
    }
    if !confirm_not_ours {
        return Err(invalid(
            "confirm_not_ours",
            "Confirme expressamente que conferiu no portal da NFS-e que a nota encontrada não pertence a esta fatura.",
        ));
    }
    if !(15..=255).contains(&reason_text.trim().chars().count()) {
        return Err(invalid(
            "reason_text",
            "Informe uma justificativa entre 15 e 255 caracteres detalhando a conferência do conflito.",
        ));
    }
    Ok(())
}

async fn load_conflict_doc(firm_id: i64, invoice_id: i64) -> laravel::Result<ConflictDocRow> {
    db::query!(
        "SELECT id, provider, environment, dps_id, issuer_cnpj, taker_document_encrypted, service_gross_cents,
                dps_xml_encrypted, access_key, nfse_number, issued_at, authorized_xml_encrypted, revision
         FROM nfse_documents
         WHERE firm_id = {firm_id} AND invoice_id = {invoice_id}
           AND status = 'incerta' AND rejection_code = 'CONFLITO_NOTA'
         ORDER BY (environment = 'producao') DESC, id DESC LIMIT 1"
    )
    .select_one_as::<ConflictDocRow>()
    .await?
    .ok_or_else(|| {
        invalid(
            "nfse",
            "Não há tentativa em 'NFS-e incerta' com conflito de identidade (CONFLITO_NOTA) nesta fatura.",
        )
    })
}

async fn verify_stored_xml_is_foreign(
    firm_id: i64,
    invoice_id: i64,
    actor_id: i64,
    doc: &ConflictDocRow,
    provider: &dyn NfseProvider,
) -> laravel::Result<()> {
    let xml = doc
        .authorized_xml_encrypted
        .as_ref()
        .map(|v| v.as_str())
        .filter(|v| !v.trim().is_empty())
        .ok_or_else(unreadable_xml_error)?;
    if roxmltree::Document::parse(xml).is_err() {
        return Err(unreadable_xml_error());
    }
    let note = build_note_from_conflict_row(doc, xml, provider);
    let expected = ExpectedNoteIdentity {
        dps_id: &doc.dps_id,
        issuer_cnpj: &doc.issuer_cnpj,
        taker_document_digits: doc.taker_document_encrypted.as_ref().map(|v| v.as_str()),
        service_gross_cents: doc.service_gross_cents,
        signed_request_xml: doc.dps_xml_encrypted.as_ref().map(|v| v.as_str()),
    };
    if provider.verify_authorized_note(&note, &expected).is_ok() {
        return finalize_matching_note_and_refuse(firm_id, invoice_id, actor_id, doc, &note, provider).await;
    }
    Ok(())
}

fn build_note_from_conflict_row(doc: &ConflictDocRow, xml: &str, provider: &dyn NfseProvider) -> AuthorizedNote {
    AuthorizedNote {
        access_key: doc.access_key.clone(),
        nfse_number: doc.nfse_number.clone(),
        issued_at: doc.issued_at,
        issued_on_date: provider.issued_on_date_from_xml(xml),
        xml: xml.to_owned(),
    }
}

async fn finalize_matching_note_and_refuse(
    firm_id: i64,
    invoice_id: i64,
    actor_id: i64,
    doc: &ConflictDocRow,
    note: &AuthorizedNote,
    provider: &dyn NfseProvider,
) -> laravel::Result<()> {
    finalize_authorized(
        firm_id,
        invoice_id,
        doc.id,
        doc.revision,
        &doc.environment,
        actor_id,
        note,
        provider,
    )
    .await?;
    Err(invalid("nfse", provider.texts().stored_note_is_ours))
}

fn unreadable_xml_error() -> laravel::Error {
    invalid(
        "nfse",
        "O XML retornado pela autoridade fiscal está ausente ou ilegível e não pode ser conferido automaticamente; não encerre o conflito por este fluxo. Verifique o documento diretamente no portal da NFS-e e acione o suporte técnico.",
    )
}

async fn close_conflict_row_tx(
    firm_id: i64,
    invoice_id: i64,
    doc: &ConflictDocRow,
    actor_id: i64,
    enc_reason: &str,
    guidance: &str,
) -> laravel::Result<()> {
    db::transaction(async |tx| {
        tx.query("SELECT id FROM invoices WHERE firm_id = $1 AND id = $2 FOR UPDATE")
            .bind(firm_id)
            .bind(invoice_id)
            .scalar::<i64>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        mark_conflict_closed_tx(tx, firm_id, doc, actor_id, enc_reason, guidance).await
    })
    .await
}

async fn mark_conflict_closed_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    doc: &ConflictDocRow,
    actor_id: i64,
    enc_reason: &str,
    guidance: &str,
) -> laravel::Result<()> {
    let updated = tx
        .query(
            "UPDATE nfse_documents
             SET status = 'encerrada_conflito', cancellation_reason_encrypted = $1,
                 rejection_guidance = $2, cancelled_at = NOW(), cancelled_by_user_id = $3,
                 revision = revision + 1, updated_at = NOW()
             WHERE firm_id = $4 AND id = $5 AND status = 'incerta'
               AND rejection_code = 'CONFLITO_NOTA' AND revision = $6",
        )
        .bind(enc_reason)
        .bind(guidance)
        .bind(actor_id)
        .bind(firm_id)
        .bind(doc.id)
        .bind(doc.revision)
        .update()
        .await?;
    if updated == 0 {
        return Err(laravel::abort(409));
    }
    Ok(())
}

async fn record_conflict_closed_audit(firm_id: i64, invoice_id: i64, actor_id: i64, doc: &ConflictDocRow) {
    let _ = record_activity(
        Some(firm_id),
        Some(actor_id),
        "finance.nfse.conflict_closed",
        Some("nfse_document"),
        Some(doc.id),
        json!({
            "invoice_id": invoice_id,
            "nfse_document_id": doc.id,
            "dps_id": doc.dps_id,
            "found_nfse_number": doc.nfse_number,
            "found_access_key": doc.access_key,
        }),
    )
    .await;
}
