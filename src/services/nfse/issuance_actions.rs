//! Reconciliation (`incerta` / stale `enviando` / `cancelando`) and cancellation orchestration
//! using each document's own provider, environment, and certificate owner (B1, B5, H2, M2) (#439).

use crate::models::User;
use crate::models::deadline_workflow::invalid;

use super::custody::{ACTION_NFSE_CANCEL, ACTION_NFSE_QUERY, load_firm_certificate_for_cnpj};
use super::errors::explain_rejection;
use super::issuance::{best_effort_usage_log, current_sao_paulo_iso, verify_and_finalize_authorized};
use super::issuance_finalize::{
    begin_cancellation, mark_cancelled, mark_not_found, revert_cancellation_to_authorized, touch_last_checked,
};
use super::issuance_queries::{StoredDocRow, load_authorized_doc_for_cancel, load_reconcilable_doc};
use super::note_verify::ExpectedNoteIdentity;
use super::preview::{NfseDocumentSummary, latest_doc_for_invoice};
use super::provider::{
    CancelNfseOutcome, CancelNfseRequest, NfseEnvironment, NfseProvider, NfseTransportError, QueryCancellationOutcome,
    QueryCancellationRequest, QueryDpsOutcome, QueryDpsRequest,
};
use super::settings::{FirmNfseSettings, get_settings};

/// Resolves an `incerta` (or stale `enviando`) emission OR a `cancelando` cancellation by querying
/// the document's OWN provider, environment, and certificate owner (B1, B5, H2, M2).
pub async fn reconcile_uncertain(firm_id: i64, invoice_id: i64, actor: &User) -> laravel::Result<NfseDocumentSummary> {
    let doc = load_reconcilable_doc(firm_id, invoice_id).await?;
    let provider = super::resolve_provider_by_code(firm_id, &doc.provider)
        .ok_or_else(|| invalid("nfse", "O provedor original desta NFS-e não está disponível."))?;
    let settings = get_settings(firm_id).await?;
    let (cert_id, _, loaded_cert) = load_firm_certificate_for_cnpj(firm_id, &doc.issuer_cnpj).await?;
    if doc.status == "cancelando" {
        reconcile_pending_cancel(
            firm_id,
            invoice_id,
            actor.id,
            cert_id,
            &doc,
            &settings,
            &loaded_cert,
            provider.as_ref(),
        )
        .await?;
    } else {
        reconcile_uncertain_emit(
            firm_id,
            invoice_id,
            actor.id,
            cert_id,
            &doc,
            &settings,
            &loaded_cert,
            provider.as_ref(),
        )
        .await?;
    }
    latest_doc_for_invoice(firm_id, invoice_id)
        .await?
        .ok_or_else(|| laravel::abort(500))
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
        taker_document_digits: doc.taker_document_digits.as_deref(),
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
        Ok(QueryCancellationOutcome::NotFound) => {
            revert_cancellation_to_authorized(firm_id, doc.id, doc.revision).await
        }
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
    latest_doc_for_invoice(firm_id, invoice_id)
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
    let event_at_iso = current_sao_paulo_iso()?;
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
