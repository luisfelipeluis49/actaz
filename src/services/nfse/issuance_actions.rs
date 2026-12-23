//! Reconciliation (`incerta` / stale `enviando` / `cancelando`) and cancellation orchestration
//! using each document's own provider, environment, and certificate owner (B1, B5, H2, M2) (#439).

use laravel::crypt;
use laravel::db;
use serde_json::json;

use crate::models::deadline_workflow::invalid;
use crate::models::{Firm, FirmPolicy, User, record_activity};

use super::custody::{ACTION_NFSE_CANCEL, ACTION_NFSE_QUERY, load_firm_certificate_for_cnpj};
use super::errors::explain_rejection;
use super::issuance::{best_effort_usage_log, current_sao_paulo_iso, verify_and_finalize_authorized};
use super::issuance_cancel::{
    begin_cancellation, keep_cancelling_after_not_found, mark_cancelled, revert_cancellation_to_authorized,
};
use super::issuance_finalize::{mark_not_found, repair_invoice_mirror, touch_last_checked};
use super::issuance_queries::{
    StoredDocRow, find_out_of_sync_authorized_doc, load_authorized_doc_for_cancel, load_reconcilable_doc,
};
use super::note_verify::ExpectedNoteIdentity;
use super::preview::{NfseDocumentSummary, load_doc_summary_by_id};
use super::provider::{
    CancelNfseOutcome, CancelNfseRequest, NfseEnvironment, NfseProvider, NfseTransportError, QueryCancellationOutcome,
    QueryCancellationRequest, QueryDpsOutcome, QueryDpsRequest,
};
use super::settings::{FirmNfseSettings, get_settings};

/// Resolves an `incerta` (or stale `enviando`) emission, a stale `cancelando` cancellation, OR
/// repairs an out-of-sync `producao` `autorizada` invoice mirror locally with zero network calls (#1, #3, B1, B5, H2, M2).
pub async fn reconcile_uncertain(firm_id: i64, invoice_id: i64, actor: &User) -> laravel::Result<NfseDocumentSummary> {
    if let Some(doc_id) = find_out_of_sync_authorized_doc(firm_id, invoice_id).await? {
        repair_invoice_mirror(firm_id, invoice_id, doc_id, actor.id).await?;
        return load_doc_summary_by_id(firm_id, doc_id)
            .await?
            .ok_or_else(|| laravel::abort(500));
    }
    let doc = load_reconcilable_doc(firm_id, invoice_id).await?;
    dispatch_reconcile_provider(firm_id, invoice_id, actor.id, &doc).await?;
    load_doc_summary_by_id(firm_id, doc.id)
        .await?
        .ok_or_else(|| laravel::abort(500))
}

async fn dispatch_reconcile_provider(
    firm_id: i64,
    invoice_id: i64,
    actor_id: i64,
    doc: &StoredDocRow,
) -> laravel::Result<()> {
    let provider = super::resolve_provider_by_code(firm_id, &doc.provider)
        .ok_or_else(|| invalid("nfse", "O provedor original desta NFS-e não está disponível."))?;
    let settings = get_settings(firm_id).await?;
    let (cert_id, _, loaded_cert) = load_firm_certificate_for_cnpj(firm_id, &doc.issuer_cnpj).await?;
    if doc.status == "cancelando" {
        reconcile_pending_cancel(
            firm_id,
            invoice_id,
            actor_id,
            cert_id,
            doc,
            &settings,
            &loaded_cert,
            provider.as_ref(),
        )
        .await
    } else {
        reconcile_uncertain_emit(
            firm_id,
            invoice_id,
            actor_id,
            cert_id,
            doc,
            &settings,
            &loaded_cert,
            provider.as_ref(),
        )
        .await
    }
}

/// Administrator-only resolution for `incerta` + `CONFLITO_NOTA`: closes the attempt in terminal
/// state `encerrada_conflito` (outside the active unique index) with an audit entry (#2).
pub async fn resolve_identity_conflict(
    firm: &Firm,
    invoice_id: i64,
    reason_text: &str,
    actor: &User,
) -> laravel::Result<NfseDocumentSummary> {
    if !FirmPolicy::manage_site_identity(actor, firm).await {
        return Err(laravel::abort_with(
            403,
            "Apenas administradores do escritório podem encerrar uma tentativa em conflito de identidade.",
        ));
    }
    let trimmed = reason_text.trim();
    if !(15..=255).contains(&trimmed.chars().count()) {
        return Err(invalid(
            "reason_text",
            "Informe uma justificativa entre 15 e 255 caracteres detalhando a conferência do conflito.",
        ));
    }
    let enc_reason = crypt::encrypt_string(trimmed)?;
    let (doc_id, dps_id) = close_conflict_row_tx(firm.id, invoice_id, actor.id, &enc_reason).await?;
    let _ = record_activity(
        Some(firm.id),
        Some(actor.id),
        "finance.nfse.conflict_closed",
        Some("nfse_document"),
        Some(doc_id),
        json!({ "invoice_id": invoice_id, "nfse_document_id": doc_id, "dps_id": dps_id }),
    )
    .await;
    load_doc_summary_by_id(firm.id, doc_id)
        .await?
        .ok_or_else(|| laravel::abort(500))
}

async fn close_conflict_row_tx(
    firm_id: i64,
    invoice_id: i64,
    actor_id: i64,
    enc_reason: &str,
) -> laravel::Result<(i64, String)> {
    db::transaction(async |tx| {
        tx.query("SELECT id FROM invoices WHERE firm_id = $1 AND id = $2 FOR UPDATE")
            .bind(firm_id)
            .bind(invoice_id)
            .scalar::<i64>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        let (doc_id, dps_id, rev) = lock_conflict_doc_tx(tx, firm_id, invoice_id).await?;
        mark_conflict_closed_tx(tx, firm_id, doc_id, rev, actor_id, enc_reason).await?;
        Ok((doc_id, dps_id))
    })
    .await
}

async fn lock_conflict_doc_tx(
    tx: &mut laravel::db::Transaction<'_>,
    firm_id: i64,
    invoice_id: i64,
) -> laravel::Result<(i64, String, i64)> {
    tx.query(
        "SELECT id, dps_id, revision FROM nfse_documents
         WHERE firm_id = $1 AND invoice_id = $2
           AND status = 'incerta' AND rejection_code = 'CONFLITO_NOTA'
         ORDER BY (environment = 'producao') DESC, id DESC LIMIT 1 FOR UPDATE",
    )
    .bind(firm_id)
    .bind(invoice_id)
    .select_one_as::<(i64, String, i64)>()
    .await?
    .ok_or_else(|| {
        invalid(
            "nfse",
            "Não há tentativa em estado 'incerta' com conflito de identidade (CONFLITO_NOTA) nesta fatura.",
        )
    })
}

async fn mark_conflict_closed_tx(
    tx: &mut laravel::db::Transaction<'_>,
    firm_id: i64,
    doc_id: i64,
    rev: i64,
    actor_id: i64,
    enc_reason: &str,
) -> laravel::Result<()> {
    let guidance = "Tentativa encerrada por conflito de identidade. Configure nas definições de NFS-e uma série exclusiva de DPS que nenhum outro sistema utilize antes de emitir novamente.";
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
        .bind(doc_id)
        .bind(rev)
        .update()
        .await?;
    if updated == 0 {
        return Err(laravel::abort(409));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn reconcile_uncertain_emit(
    firm_id: i64,
    invoice_id: i64,
    actor_id: i64,
    cert_id: i64,
    doc: &StoredDocRow,
    settings: &FirmNfseSettings,
    loaded_cert: &crate::services::certificates::LoadedA1Certificate,
    provider: &dyn NfseProvider,
) -> laravel::Result<()> {
    let res = provider
        .query_by_dps_id(QueryDpsRequest {
            environment: NfseEnvironment::from_db(&doc.environment),
            dps_id: &doc.dps_id,
            issuer_cnpj: &doc.issuer_cnpj,
            issuer_im: settings.municipal_registration.as_deref(),
            document_series: &doc.dps_series,
            document_number: doc.dps_number,
            cert: loaded_cert,
        })
        .await;
    let outcome = if res.is_ok() { "ok" } else { "error" };
    let save_res = apply_query_outcome(firm_id, invoice_id, actor_id, doc, res).await;
    best_effort_usage_log(
        firm_id,
        Some(cert_id),
        Some(actor_id),
        Some(doc.id),
        ACTION_NFSE_QUERY,
        outcome,
    )
    .await;
    save_res
}

fn expected_from_doc(doc: &StoredDocRow) -> ExpectedNoteIdentity<'_> {
    ExpectedNoteIdentity {
        dps_id: &doc.dps_id,
        issuer_cnpj: &doc.issuer_cnpj,
        taker_document_digits: doc.taker_document_encrypted.as_ref().map(|v| v.as_str()),
        service_gross_cents: doc.service_gross_cents,
    }
}

async fn apply_query_outcome(
    firm_id: i64,
    invoice_id: i64,
    actor_id: i64,
    doc: &StoredDocRow,
    res: Result<QueryDpsOutcome, NfseTransportError>,
) -> laravel::Result<()> {
    match res {
        Ok(QueryDpsOutcome::Found(note)) => {
            let expected = expected_from_doc(doc);
            verify_and_finalize_authorized(
                firm_id,
                invoice_id,
                doc.id,
                doc.revision,
                &doc.environment,
                actor_id,
                &expected,
                &note,
            )
            .await
        }
        Ok(QueryDpsOutcome::NotFound) => mark_not_found(firm_id, doc.id, doc.revision, actor_id).await,
        Err(_) => touch_last_checked(firm_id, doc.id, doc.revision).await,
    }
}

#[allow(clippy::too_many_arguments)]
async fn reconcile_pending_cancel(
    firm_id: i64,
    invoice_id: i64,
    actor_id: i64,
    cert_id: i64,
    doc: &StoredDocRow,
    settings: &FirmNfseSettings,
    loaded_cert: &crate::services::certificates::LoadedA1Certificate,
    provider: &dyn NfseProvider,
) -> laravel::Result<()> {
    let res = provider
        .query_cancellation_event(QueryCancellationRequest {
            environment: NfseEnvironment::from_db(&doc.environment),
            access_key: doc.access_key.as_deref(),
            nfse_number: doc.nfse_number.as_deref(),
            issuer_cnpj: &doc.issuer_cnpj,
            issuer_im: settings.municipal_registration.as_deref(),
            cert: loaded_cert,
        })
        .await;
    let outcome = if res.is_ok() { "ok" } else { "error" };
    let save_res = apply_cancel_query_outcome(firm_id, invoice_id, actor_id, doc, res).await;
    best_effort_usage_log(
        firm_id,
        Some(cert_id),
        Some(actor_id),
        Some(doc.id),
        ACTION_NFSE_QUERY,
        outcome,
    )
    .await;
    save_res
}

async fn apply_cancel_query_outcome(
    firm_id: i64,
    invoice_id: i64,
    actor_id: i64,
    doc: &StoredDocRow,
    res: Result<QueryCancellationOutcome, NfseTransportError>,
) -> laravel::Result<()> {
    match res {
        Ok(QueryCancellationOutcome::Cancelled { event_xml }) => {
            mark_cancelled(
                firm_id,
                invoice_id,
                doc.id,
                doc.revision,
                &doc.environment,
                actor_id,
                &event_xml,
            )
            .await
        }
        Ok(QueryCancellationOutcome::NotFound) => keep_cancelling_after_not_found(firm_id, doc.id, doc.revision).await,
        Err(_) => touch_last_checked(firm_id, doc.id, doc.revision).await,
    }
}

/// Cancels an authorized NFS-e at the tax authority using the document's OWN provider, environment,
/// and certificate owner, moving through `cancelando` so lost responses are recoverable (H2, M2).
pub async fn cancel_authorized(
    firm_id: i64,
    invoice_id: i64,
    reason_code: &str,
    reason_text: &str,
    actor: &User,
) -> laravel::Result<NfseDocumentSummary> {
    validate_cancel_reason(reason_code, reason_text)?;
    let doc = load_authorized_doc_for_cancel(firm_id, invoice_id).await?;
    let provider = super::resolve_provider_by_code(firm_id, &doc.provider)
        .ok_or_else(|| invalid("reason_text", "O provedor original desta NFS-e não está disponível."))?;
    let settings = get_settings(firm_id).await?;
    let (cert_id, _, loaded_cert) = load_firm_certificate_for_cnpj(firm_id, &doc.issuer_cnpj).await?;
    let cancel_rev = begin_cancellation(firm_id, doc.id, doc.revision, reason_code.trim(), reason_text.trim()).await?;
    let res = send_cancel_request(
        &doc,
        &settings,
        &loaded_cert,
        reason_code,
        reason_text,
        provider.as_ref(),
    )
    .await?;
    let outcome = if res.is_ok() { "ok" } else { "error" };
    let save_res = apply_cancel_outcome(firm_id, invoice_id, &doc, cancel_rev, actor.id, res).await;
    best_effort_usage_log(
        firm_id,
        Some(cert_id),
        Some(actor.id),
        Some(doc.id),
        ACTION_NFSE_CANCEL,
        outcome,
    )
    .await;
    save_res?;
    load_doc_summary_by_id(firm_id, doc.id)
        .await?
        .ok_or_else(|| laravel::abort(500))
}

async fn send_cancel_request(
    doc: &StoredDocRow,
    settings: &FirmNfseSettings,
    loaded_cert: &crate::services::certificates::LoadedA1Certificate,
    reason_code: &str,
    reason_text: &str,
    provider: &dyn NfseProvider,
) -> laravel::Result<Result<CancelNfseOutcome, NfseTransportError>> {
    let event_at_iso = current_sao_paulo_iso();
    Ok(provider
        .cancel_nfse(CancelNfseRequest {
            environment: NfseEnvironment::from_db(&doc.environment),
            access_key: doc.access_key.as_deref(),
            nfse_number: doc.nfse_number.as_deref(),
            issuer_cnpj: &doc.issuer_cnpj,
            issuer_im: settings.municipal_registration.as_deref(),
            reason_code: reason_code.trim(),
            reason_text: reason_text.trim(),
            event_at_iso: &event_at_iso,
            cert: loaded_cert,
        })
        .await)
}

async fn apply_cancel_outcome(
    firm_id: i64,
    invoice_id: i64,
    doc: &StoredDocRow,
    cancel_rev: i64,
    actor_id: i64,
    res: Result<CancelNfseOutcome, NfseTransportError>,
) -> laravel::Result<()> {
    match res {
        Ok(CancelNfseOutcome::Cancelled { event_xml }) => {
            mark_cancelled(
                firm_id,
                invoice_id,
                doc.id,
                cancel_rev,
                &doc.environment,
                actor_id,
                &event_xml,
            )
            .await
        }
        Ok(CancelNfseOutcome::Rejected { code, message }) => {
            revert_cancellation_to_authorized(firm_id, doc.id, cancel_rev).await?;
            let plain = explain_rejection(&code, &message);
            let msg = format!("{} ({}) — {}", plain.message, plain.code, plain.guidance);
            Err(invalid("reason_text", &msg))
        }
        Err(_) => Ok(()),
    }
}

fn validate_cancel_reason(reason_code: &str, reason_text: &str) -> laravel::Result<()> {
    if !matches!(reason_code.trim(), "1" | "2" | "9") {
        return Err(invalid(
            "reason_code",
            "Selecione o motivo oficial do cancelamento (1 - Erro na emissão, 2 - Serviço não prestado ou 9 - Outros).",
        ));
    }
    let len = reason_text.trim().chars().count();
    if !(15..=255).contains(&len) {
        return Err(invalid(
            "reason_text",
            "A justificativa do cancelamento deve ter entre 15 e 255 caracteres.",
        ));
    }
    Ok(())
}
