//! Lookups at the authority for a document whose result is not settled (`incerta`, `nao_localizada`, stale
//! `enviando`, `cancelando`), with the document's own provider, environment, and certificate owner
//! (B1, B5, H2, M1, M2) (#439, #459).

use crate::models::User;
use crate::models::deadline_workflow::invalid;
use crate::services::certificates::LoadedA1Certificate;

use super::contract::{ExpectedNoteIdentity, StateText};
use super::custody::{ACTION_NFSE_QUERY, load_firm_certificate_for_cnpj};
use super::issuance::{best_effort_usage_log, store_returned_note, store_sighting};
use super::issuance_cancel::{EndedNote, mark_cancelled, note_pending_cancellation};
use super::issuance_close::AttemptRef;
use super::issuance_mirror::repair_invoice_mirror;
use super::issuance_queries::{StoredDocRow, find_out_of_sync_authorized_doc, load_reconcilable_doc};
use super::issuance_unsettled::{begin_lookup, mark_not_found, note_unclear_lookup, touch_last_checked};
use super::preview::{NfseDocumentSummary, load_doc_summary_by_id};
use super::provider::{
    NfseEnvironment, NfseProvider, NfseTransportError, QueryCancellationOutcome, QueryCancellationRequest,
    QueryDpsOutcome, QueryDpsRequest,
};
use super::settings::{FirmNfseSettings, get_settings};
use super::state_notes::{
    CANCEL_LOOKUP_UNANSWERED, CODE_CANCEL_NOT_FOUND, CODE_LOOKUP_UNANSWERED, replaced_message, unanswered,
};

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

pub(super) struct ActionCtx<'a> {
    pub firm_id: i64,
    pub invoice_id: i64,
    pub actor_id: i64,
    pub cert_id: i64,
    pub settings: &'a FirmNfseSettings,
    pub cert: &'a LoadedA1Certificate,
    pub provider: &'a dyn NfseProvider,
}

async fn reconcile_uncertain_emit(ctx: &ActionCtx<'_>, doc: &StoredDocRow) -> laravel::Result<()> {
    begin_lookup(ctx.firm_id, doc).await?;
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
    let attempt = AttemptRef {
        firm_id: ctx.firm_id,
        invoice_id: ctx.invoice_id,
        document_id: doc.id,
    };
    match res {
        Ok(QueryDpsOutcome::Found(note)) => {
            store_returned_note(attempt, ctx.actor_id, &expected_from_doc(doc), &note, ctx.provider).await
        }
        // The note the authority showed earlier still has to be explained: finding nothing now does not end that.
        Ok(QueryDpsOutcome::NotFound) if doc.has_known_note() => {
            touch_last_checked(ctx.firm_id, doc.id, doc.revision).await
        }
        Ok(QueryDpsOutcome::NotFound) => mark_not_found(ctx.firm_id, ctx.actor_id, doc, ctx.provider).await,
        Err(error) => match error.seen_note() {
            Some((number, message)) => store_sighting(attempt, ctx.actor_id, number, message, ctx.provider).await,
            None => record_unsettled_lookup(ctx, doc, &error).await,
        },
    }
}

async fn record_unsettled_lookup(
    ctx: &ActionCtx<'_>,
    doc: &StoredDocRow,
    error: &NfseTransportError,
) -> laravel::Result<()> {
    let authority_answered = matches!(error, NfseTransportError::UnclearReply { .. });
    if doc.has_known_note() || (!authority_answered && doc.status == "incerta") {
        return touch_last_checked(ctx.firm_id, doc.id, doc.revision).await;
    }
    let (code, message) = unanswered(error);
    note_unclear_lookup(ctx.firm_id, doc, code, message).await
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

/// What a lookup of a cancellation found. A note that ended is already stored as such.
pub(super) enum CancellationLookup {
    Ended,
    NotFound,
    /// No clear answer: the note may or may not be cancelled.
    Failed,
}

/// Looks the cancellation up and, when the note ended, moves the document at `rev` to `cancelada`.
pub(super) async fn look_up_cancellation(
    ctx: &ActionCtx<'_>,
    doc: &StoredDocRow,
    rev: i64,
) -> laravel::Result<CancellationLookup> {
    let ended = match query_cancel_events_with_log(ctx, doc).await {
        Ok(QueryCancellationOutcome::Cancelled { event_xml }) => EndedNote {
            event_xml,
            replaced: None,
        },
        Ok(QueryCancellationOutcome::Replaced {
            event_xml,
            substitute_key,
        }) => EndedNote {
            event_xml,
            replaced: Some(replaced_message(substitute_key.as_deref())),
        },
        Ok(QueryCancellationOutcome::NotFound) => return Ok(CancellationLookup::NotFound),
        Err(_) => return Ok(CancellationLookup::Failed),
    };
    store_ended(ctx, doc, rev, &ended).await?;
    Ok(CancellationLookup::Ended)
}

pub(super) async fn store_ended(
    ctx: &ActionCtx<'_>,
    doc: &StoredDocRow,
    rev: i64,
    ended: &EndedNote,
) -> laravel::Result<()> {
    mark_cancelled(
        ctx.firm_id,
        ctx.invoice_id,
        doc.id,
        rev,
        &doc.environment,
        ctx.actor_id,
        ended,
    )
    .await
}

async fn reconcile_pending_cancel(ctx: &ActionCtx<'_>, doc: &StoredDocRow) -> laravel::Result<()> {
    let (code, text) = match look_up_cancellation(ctx, doc, doc.revision).await? {
        CancellationLookup::Ended => return Ok(()),
        CancellationLookup::NotFound => (CODE_CANCEL_NOT_FOUND, ctx.provider.texts().cancellation_not_found),
        CancellationLookup::Failed => (CODE_LOOKUP_UNANSWERED, CANCEL_LOOKUP_UNANSWERED),
    };
    note_still_pending(ctx, doc, code, text).await
}

/// A lookup that did not end the note says so on the page, but never replaces the reason of a refusal.
pub(super) async fn note_still_pending(
    ctx: &ActionCtx<'_>,
    doc: &StoredDocRow,
    code: &str,
    text: StateText,
) -> laravel::Result<()> {
    if doc.has_stored_refusal() {
        return touch_last_checked(ctx.firm_id, doc.id, doc.revision).await;
    }
    note_pending_cancellation(ctx.firm_id, doc.id, doc.revision, code, text).await
}
