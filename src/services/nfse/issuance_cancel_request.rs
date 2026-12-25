//! Asking the authority to cancel an authorized note, and the safe retry of a request whose result was lost
//! (H2, M1, M2) (#439, #459).

use crate::models::User;
use crate::models::deadline_workflow::invalid;

use super::custody::{ACTION_NFSE_CANCEL, load_firm_certificate_for_cnpj};
use super::issuance::{best_effort_usage_log, current_sao_paulo_iso};
use super::issuance_actions::{ActionCtx, CancellationLookup, look_up_cancellation, note_still_pending, store_ended};
use super::issuance_cancel::{
    EarlierRequest, EndedNote, begin_cancellation, claim_stale_cancellation_retry, earlier_request,
    note_pending_cancellation, restore_earlier_request, revert_cancellation_to_authorized, store_unconfirmed_refusal,
};
use super::issuance_queries::{StoredDocRow, load_authorized_doc_for_cancel};
use super::preview::{NfseDocumentSummary, load_doc_summary_by_id};
use super::provider::{CancelNfseOutcome, CancelNfseRequest, NfseEnvironment, NfseTransportError};
use super::settings::get_settings;
use super::state_notes::{
    CANCEL_LOOKUP_UNANSWERED, CANCEL_UNCONFIRMED, CODE_CANCEL_UNCONFIRMED, CODE_LOOKUP_UNANSWERED,
};

/// How a cancellation request ended, so that the page says only what happened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CancellationOutcome {
    /// The authority confirmed that the note is no longer valid.
    Cancelled,
    /// The lookup before a new request had no clear answer, so nothing was sent.
    LookupFailed,
    /// The request was sent and the result is unknown.
    NoReply,
    /// The authority refused, and the lookup that should confirm it had no clear answer.
    RefusalUnconfirmed,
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
    let (doc, _) = request_cancellation(firm_id, invoice_id, reason_code, reason_text, actor).await?;
    Ok(doc)
}

/// Same as `cancel_authorized`, and says how the request ended.
pub async fn request_cancellation(
    firm_id: i64,
    invoice_id: i64,
    reason_code: &str,
    reason_text: &str,
    actor: &User,
) -> laravel::Result<(NfseDocumentSummary, CancellationOutcome)> {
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
    let outcome = execute_cancel_or_retry(&ctx, &doc, reason_code.trim(), reason_text.trim()).await?;
    let summary = load_doc_summary_by_id(firm_id, doc.id)
        .await?
        .ok_or_else(|| laravel::abort(500))?;
    Ok((summary, outcome))
}

async fn execute_cancel_or_retry(
    ctx: &ActionCtx<'_>,
    doc: &StoredDocRow,
    reason_code: &str,
    reason_text: &str,
) -> laravel::Result<CancellationOutcome> {
    let (cancel_rev, earlier) = if doc.status == "cancelando" {
        match look_up_cancellation(ctx, doc, doc.revision).await? {
            CancellationLookup::Ended => return Ok(CancellationOutcome::Cancelled),
            // The note may already be cancelled, so without a clear answer no second request is sent (M1).
            CancellationLookup::Failed => {
                note_still_pending(ctx, doc, CODE_LOOKUP_UNANSWERED, CANCEL_LOOKUP_UNANSWERED).await?;
                return Ok(CancellationOutcome::LookupFailed);
            }
            CancellationLookup::NotFound => {
                let earlier = earlier_request(ctx.firm_id, doc.id, doc.revision).await?;
                let rev = claim_stale_cancellation_retry(ctx.firm_id, doc.id, doc.revision, reason_code, reason_text);
                (rev.await?, Some(earlier))
            }
        }
    } else {
        let rev = begin_cancellation(ctx.firm_id, doc.id, doc.revision, reason_code, reason_text).await?;
        (rev, None)
    };
    let res = send_cancel_request(ctx, doc, reason_code, reason_text).await;
    let logged = if res.is_ok() { "ok" } else { "error" };
    let saved = match res {
        Err(NfseTransportError::Config(detail)) => undo_unsent_request(ctx, doc, cancel_rev, earlier, &detail).await,
        res => apply_cancel_outcome(ctx, doc, cancel_rev, res).await,
    };
    log_certificate_use(ctx, doc, logged).await;
    saved
}

async fn log_certificate_use(ctx: &ActionCtx<'_>, doc: &StoredDocRow, result: &'static str) {
    best_effort_usage_log(
        ctx.firm_id,
        Some(ctx.cert_id),
        Some(ctx.actor_id),
        Some(doc.id),
        ACTION_NFSE_CANCEL,
        result,
    )
    .await;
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
    res: Result<CancelNfseOutcome, NfseTransportError>,
) -> laravel::Result<CancellationOutcome> {
    match res {
        Ok(CancelNfseOutcome::Cancelled { event_xml }) => {
            let ended = EndedNote {
                event_xml,
                replaced: None,
            };
            store_ended(ctx, doc, cancel_rev, &ended).await?;
            Ok(CancellationOutcome::Cancelled)
        }
        Ok(CancelNfseOutcome::Rejected { code, message }) => {
            verify_rejection_against_events(ctx, doc, cancel_rev, &code, &message).await
        }
        Err(_) => {
            let (code, text) = (CODE_CANCEL_UNCONFIRMED, CANCEL_UNCONFIRMED);
            note_pending_cancellation(ctx.firm_id, doc.id, cancel_rev, code, text).await?;
            Ok(CancellationOutcome::NoReply)
        }
    }
}

/// M2: A refusal can hide an already-cancelled note (on the portal or from an earlier POST).
/// Always query cancellation events before deciding: `cancelada` if found, `cancelando` with the refusal
/// stored if the query fails, and `autorizada` ONLY when the query clearly reports `NotFound`.
async fn verify_rejection_against_events(
    ctx: &ActionCtx<'_>,
    doc: &StoredDocRow,
    cancel_rev: i64,
    code: &str,
    message: &str,
) -> laravel::Result<CancellationOutcome> {
    let refusal = ctx.provider.explain_rejection(code, message);
    match look_up_cancellation(ctx, doc, cancel_rev).await? {
        CancellationLookup::Ended => Ok(CancellationOutcome::Cancelled),
        CancellationLookup::Failed => {
            store_unconfirmed_refusal(ctx.firm_id, doc.id, cancel_rev, &refusal).await?;
            Ok(CancellationOutcome::RefusalUnconfirmed)
        }
        CancellationLookup::NotFound => {
            revert_cancellation_to_authorized(ctx.firm_id, doc.id, cancel_rev).await?;
            let msg = format!("{} ({}) — {}", refusal.message, refusal.code, refusal.guidance);
            Err(invalid("reason_text", &msg))
        }
    }
}

/// The request could not be prepared, so nothing was sent: the document goes back to where it was.
async fn undo_unsent_request(
    ctx: &ActionCtx<'_>,
    doc: &StoredDocRow,
    cancel_rev: i64,
    earlier: Option<EarlierRequest>,
    detail: &str,
) -> laravel::Result<CancellationOutcome> {
    match earlier {
        Some(earlier) => restore_earlier_request(ctx.firm_id, doc.id, cancel_rev, &earlier).await?,
        None => revert_cancellation_to_authorized(ctx.firm_id, doc.id, cancel_rev).await?,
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
