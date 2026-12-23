//! Reconciliation (`incerta` / stale `enviando` / `cancelando`) and cancellation orchestration
//! using each document's own provider, environment, and certificate owner (B1, B5, H2, M1, M2) (#439).

use crate::models::User;
use crate::models::deadline_workflow::invalid;
use crate::services::certificates::LoadedA1Certificate;

use super::contract::ExpectedNoteIdentity;
use super::custody::{ACTION_NFSE_CANCEL, ACTION_NFSE_QUERY, load_firm_certificate_for_cnpj};
use super::issuance::{best_effort_usage_log, current_sao_paulo_iso, verify_and_finalize_authorized};
use super::issuance_cancel::{
    begin_cancellation, claim_stale_cancellation_retry, keep_cancelling_after_not_found, mark_cancelled,
    revert_cancellation_to_authorized,
};
use super::issuance_finalize::repair_invoice_mirror;
use super::issuance_queries::{
    StoredDocRow, find_out_of_sync_authorized_doc, load_authorized_doc_for_cancel, load_reconcilable_doc,
};
use super::issuance_unsettled::{mark_not_found, note_unclear_lookup, touch_last_checked};
use super::preview::{NfseDocumentSummary, load_doc_summary_by_id};
use super::provider::{
    CancelNfseOutcome, CancelNfseRequest, NfseEnvironment, NfseProvider, NfseTransportError, QueryCancellationOutcome,
    QueryCancellationRequest, QueryDpsOutcome, QueryDpsRequest,
};
use super::settings::{FirmNfseSettings, get_settings};

/// Resolves an `incerta` (or stale `enviando`) emission, a stale `cancelando` cancellation, OR
/// repairs an out-of-sync `producao` `autorizada` invoice mirror locally with zero network calls (#1, #3, B1, B5, H2, M2).
pub async fn reconcile_uncertain(firm_id: i64, invoice_id: i64, actor: &User) -> laravel::Result<NfseDocumentSummary> {
    reconcile_uncertain_for(firm_id, invoice_id, None, actor).await
}

/// Same as `reconcile_uncertain`, optionally targeting a specific `document_id` scoped strictly
/// to `(firm_id, invoice_id)` so a test note beside a production note can also be looked up.
pub async fn reconcile_uncertain_for(
    firm_id: i64,
    invoice_id: i64,
    document_id: Option<i64>,
    actor: &User,
) -> laravel::Result<NfseDocumentSummary> {
    if let Some(doc_id) = find_out_of_sync_authorized_doc(firm_id, invoice_id, document_id).await? {
        repair_invoice_mirror(firm_id, invoice_id, doc_id, actor.id).await?;
        return load_doc_summary_by_id(firm_id, doc_id)
            .await?
            .ok_or_else(|| laravel::abort(500));
    }
    let doc = load_reconcilable_doc(firm_id, invoice_id, document_id).await?;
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
    let ctx = ActionCtx {
        firm_id,
        invoice_id,
        actor_id,
        cert_id,
        settings: &settings,
        cert: &loaded_cert,
        provider: provider.as_ref(),
    };
    if doc.status == "cancelando" {
        reconcile_pending_cancel(&ctx, doc).await
    } else {
        reconcile_uncertain_emit(&ctx, doc).await
    }
}

struct ActionCtx<'a> {
    firm_id: i64,
    invoice_id: i64,
    actor_id: i64,
    cert_id: i64,
    settings: &'a FirmNfseSettings,
    cert: &'a LoadedA1Certificate,
    provider: &'a dyn NfseProvider,
}

async fn reconcile_uncertain_emit(ctx: &ActionCtx<'_>, doc: &StoredDocRow) -> laravel::Result<()> {
    let res = ctx
        .provider
        .query_by_dps_id(QueryDpsRequest {
            environment: NfseEnvironment::from_db(&doc.environment),
            dps_id: &doc.dps_id,
            issuer_cnpj: &doc.issuer_cnpj,
            issuer_im: ctx.settings.municipal_registration.as_deref(),
            document_series: &doc.dps_series,
            document_number: doc.dps_number,
            cert: ctx.cert,
        })
        .await;
    let outcome = if res.is_ok() { "ok" } else { "error" };
    let save_res = apply_query_outcome(ctx, doc, res).await;
    best_effort_usage_log(
        ctx.firm_id,
        Some(ctx.cert_id),
        Some(ctx.actor_id),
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
        signed_request_xml: doc.dps_xml_encrypted.as_ref().map(|v| v.as_str()),
    }
}

async fn apply_query_outcome(
    ctx: &ActionCtx<'_>,
    doc: &StoredDocRow,
    res: Result<QueryDpsOutcome, NfseTransportError>,
) -> laravel::Result<()> {
    match res {
        Ok(QueryDpsOutcome::Found(note)) => {
            let expected = expected_from_doc(doc);
            verify_and_finalize_authorized(
                ctx.firm_id,
                ctx.invoice_id,
                doc.id,
                doc.revision,
                &doc.environment,
                ctx.actor_id,
                &expected,
                &note,
                ctx.provider,
            )
            .await
        }
        Ok(QueryDpsOutcome::NotFound) => {
            mark_not_found(
                ctx.firm_id,
                doc.id,
                doc.revision,
                ctx.actor_id,
                &doc.environment,
                ctx.provider,
            )
            .await
        }
        Err(NfseTransportError::UnclearReply { code, message }) => {
            note_unclear_lookup(ctx.firm_id, doc.id, doc.revision, &code, &message).await
        }
        Err(_) => touch_last_checked(ctx.firm_id, doc.id, doc.revision).await,
    }
}

async fn query_cancel_events_with_log(
    ctx: &ActionCtx<'_>,
    doc: &StoredDocRow,
) -> Result<QueryCancellationOutcome, NfseTransportError> {
    let res = ctx
        .provider
        .query_cancellation_event(QueryCancellationRequest {
            environment: NfseEnvironment::from_db(&doc.environment),
            dps_id: &doc.dps_id,
            access_key: doc.access_key.as_deref(),
            nfse_number: doc.nfse_number.as_deref(),
            issuer_cnpj: &doc.issuer_cnpj,
            issuer_im: ctx.settings.municipal_registration.as_deref(),
            cert: ctx.cert,
        })
        .await;
    let outcome = if res.is_ok() { "ok" } else { "error" };
    best_effort_usage_log(
        ctx.firm_id,
        Some(ctx.cert_id),
        Some(ctx.actor_id),
        Some(doc.id),
        ACTION_NFSE_QUERY,
        outcome,
    )
    .await;
    res
}

async fn reconcile_pending_cancel(ctx: &ActionCtx<'_>, doc: &StoredDocRow) -> laravel::Result<()> {
    let res = query_cancel_events_with_log(ctx, doc).await;
    match res {
        Ok(QueryCancellationOutcome::Cancelled { event_xml }) => {
            mark_cancelled(
                ctx.firm_id,
                ctx.invoice_id,
                doc.id,
                doc.revision,
                &doc.environment,
                ctx.actor_id,
                &event_xml,
            )
            .await
        }
        Ok(QueryCancellationOutcome::NotFound) => {
            let text = ctx.provider.texts().cancellation_not_found;
            keep_cancelling_after_not_found(ctx.firm_id, doc.id, doc.revision, text).await
        }
        Err(_) => touch_last_checked(ctx.firm_id, doc.id, doc.revision).await,
    }
}

/// Cancels an authorized NFS-e — or safely retries a stale `cancelando` (>120s) after querying
/// cancellation events first — using the document's OWN provider, environment, and certificate
/// owner (H2, M1, M2).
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
    let ctx = ActionCtx {
        firm_id,
        invoice_id,
        actor_id: actor.id,
        cert_id,
        settings: &settings,
        cert: &loaded_cert,
        provider: provider.as_ref(),
    };
    execute_cancel_or_retry(&ctx, &doc, reason_code.trim(), reason_text.trim()).await?;
    load_doc_summary_by_id(firm_id, doc.id)
        .await?
        .ok_or_else(|| laravel::abort(500))
}

async fn execute_cancel_or_retry(
    ctx: &ActionCtx<'_>,
    doc: &StoredDocRow,
    reason_code: &str,
    reason_text: &str,
) -> laravel::Result<()> {
    let (cancel_rev, fresh_from_authorized) = if doc.status == "cancelando" {
        let Some(rev) = prepare_stale_cancel_retry(ctx, doc, reason_code, reason_text).await? else {
            return Ok(());
        };
        (rev, false)
    } else {
        let rev = begin_cancellation(ctx.firm_id, doc.id, doc.revision, reason_code, reason_text).await?;
        (rev, true)
    };
    let res = send_cancel_request(ctx, doc, reason_code, reason_text).await;
    let outcome = if res.is_ok() { "ok" } else { "error" };
    let save_res = apply_cancel_outcome(ctx, doc, cancel_rev, fresh_from_authorized, res).await;
    best_effort_usage_log(
        ctx.firm_id,
        Some(ctx.cert_id),
        Some(ctx.actor_id),
        Some(doc.id),
        ACTION_NFSE_CANCEL,
        outcome,
    )
    .await;
    save_res
}

/// For a stale `cancelando` (>120s), queries events first: if already cancelled, marks `cancelada`
/// without resending; if query fails, stays `cancelando`; only on clear `NotFound` claims retry (M1).
async fn prepare_stale_cancel_retry(
    ctx: &ActionCtx<'_>,
    doc: &StoredDocRow,
    reason_code: &str,
    reason_text: &str,
) -> laravel::Result<Option<i64>> {
    match query_cancel_events_with_log(ctx, doc).await {
        Ok(QueryCancellationOutcome::Cancelled { event_xml }) => {
            mark_cancelled(
                ctx.firm_id,
                ctx.invoice_id,
                doc.id,
                doc.revision,
                &doc.environment,
                ctx.actor_id,
                &event_xml,
            )
            .await?;
            Ok(None)
        }
        Err(_) => {
            touch_last_checked(ctx.firm_id, doc.id, doc.revision).await?;
            Ok(None)
        }
        Ok(QueryCancellationOutcome::NotFound) => {
            let rev =
                claim_stale_cancellation_retry(ctx.firm_id, doc.id, doc.revision, reason_code, reason_text).await?;
            Ok(Some(rev))
        }
    }
}

async fn send_cancel_request(
    ctx: &ActionCtx<'_>,
    doc: &StoredDocRow,
    reason_code: &str,
    reason_text: &str,
) -> Result<CancelNfseOutcome, NfseTransportError> {
    let event_at_iso = current_sao_paulo_iso();
    ctx.provider
        .cancel_nfse(CancelNfseRequest {
            environment: NfseEnvironment::from_db(&doc.environment),
            dps_id: &doc.dps_id,
            access_key: doc.access_key.as_deref(),
            nfse_number: doc.nfse_number.as_deref(),
            issuer_cnpj: &doc.issuer_cnpj,
            issuer_im: ctx.settings.municipal_registration.as_deref(),
            reason_code,
            reason_text,
            event_at_iso: &event_at_iso,
            cert: ctx.cert,
        })
        .await
}

async fn apply_cancel_outcome(
    ctx: &ActionCtx<'_>,
    doc: &StoredDocRow,
    cancel_rev: i64,
    fresh_from_authorized: bool,
    res: Result<CancelNfseOutcome, NfseTransportError>,
) -> laravel::Result<()> {
    match res {
        Ok(CancelNfseOutcome::Cancelled { event_xml }) => {
            mark_cancelled(
                ctx.firm_id,
                ctx.invoice_id,
                doc.id,
                cancel_rev,
                &doc.environment,
                ctx.actor_id,
                &event_xml,
            )
            .await
        }
        Ok(CancelNfseOutcome::Rejected { code, message }) => {
            verify_rejection_against_events(ctx, doc, cancel_rev, &code, &message).await
        }
        Err(NfseTransportError::Config(msg)) => {
            handle_cancel_config_error(ctx, doc.id, cancel_rev, fresh_from_authorized, &msg).await
        }
        Err(_) => Ok(()),
    }
}

/// M2: A refusal can hide an already-cancelled note (on the portal or from an earlier POST).
/// Always query cancellation events before deciding: `cancelada` if found, `cancelando` if query
/// fails, and `autorizada` ONLY when the query clearly reports `NotFound`.
async fn verify_rejection_against_events(
    ctx: &ActionCtx<'_>,
    doc: &StoredDocRow,
    cancel_rev: i64,
    code: &str,
    message: &str,
) -> laravel::Result<()> {
    match query_cancel_events_with_log(ctx, doc).await {
        Ok(QueryCancellationOutcome::Cancelled { event_xml }) => {
            mark_cancelled(
                ctx.firm_id,
                ctx.invoice_id,
                doc.id,
                cancel_rev,
                &doc.environment,
                ctx.actor_id,
                &event_xml,
            )
            .await
        }
        Err(_) => touch_last_checked(ctx.firm_id, doc.id, cancel_rev).await,
        Ok(QueryCancellationOutcome::NotFound) => {
            revert_cancellation_to_authorized(ctx.firm_id, doc.id, cancel_rev).await?;
            let plain = ctx.provider.explain_rejection(code, message);
            let msg = format!("{} ({}) — {}", plain.message, plain.code, plain.guidance);
            Err(invalid("reason_text", &msg))
        }
    }
}

async fn handle_cancel_config_error(
    ctx: &ActionCtx<'_>,
    doc_id: i64,
    cancel_rev: i64,
    fresh_from_authorized: bool,
    detail: &str,
) -> laravel::Result<()> {
    if fresh_from_authorized {
        revert_cancellation_to_authorized(ctx.firm_id, doc_id, cancel_rev).await?;
    } else {
        touch_last_checked(ctx.firm_id, doc_id, cancel_rev).await?;
    }
    Err(invalid(
        "reason_text",
        &format!("Não foi possível preparar o pedido de cancelamento (nada foi transmitido): {detail}"),
    ))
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
