//! Transitions that leave a document unsettled without a note: `incerta` and `nao_localizada`, each guarded by
//! `revision` (B1, H3) (#439, ADR 0086). A note the authority showed is stored by `issuance_found`.

use laravel::db;
use serde_json::json;

use crate::models::record_activity;

use super::contract::StateText;
use super::issuance_finalize::audit_nfse_event;
use super::issuance_queries::StoredDocRow;
use super::provider::{NfseEnvironment, NfseProvider, NfseTransportError, TestModeCapability};
use super::state_notes::{
    CODE_CONFLICT, CODE_NOT_FOUND, CODE_NOTE_SEEN, CODE_RESEND_REFUSED, CODE_TEST_KEEPS_NOTHING, NOTHING_SENT_GUIDANCE,
    NOTHING_SENT_NOT_FOUND, RESEND_REFUSED_GUIDANCE, RESEND_REFUSED_NOT_FOUND, RESEND_STOPPED_GUIDANCE, unanswered,
};

pub(super) async fn mark_uncertain(
    firm_id: i64,
    doc_id: i64,
    expected_rev: i64,
    actor_id: i64,
    reply: Option<(&str, &str)>,
) -> laravel::Result<()> {
    let (code, message) = reply.unzip();
    let updated = db::query!(
        "UPDATE nfse_documents
         SET status = 'incerta', rejection_code = COALESCE({code}, rejection_code),
             rejection_message = COALESCE({message}, rejection_message),
             last_checked_at = NOW(), revision = revision + 1, updated_at = NOW()
         WHERE firm_id = {firm_id} AND id = {doc_id} AND status = 'enviando' AND revision = {expected_rev}"
    )
    .update()
    .await?;
    if updated == 0 {
        return Err(laravel::abort(409));
    }
    let _ = record_activity(
        Some(firm_id),
        Some(actor_id),
        "finance.nfse.uncertain",
        Some("nfse_document"),
        Some(doc_id),
        json!({ "nfse_document_id": doc_id }),
    )
    .await;
    Ok(())
}

/// The provider stopped before sending. `nothing_sent` stays true only when no earlier request of this
/// document had left either; after a resend the earlier request keeps its unknown result (#459).
pub(super) async fn mark_not_sent(
    firm_id: i64,
    doc_id: i64,
    expected_rev: i64,
    actor_id: i64,
    cause: &NfseTransportError,
    nothing_sent: bool,
) -> laravel::Result<()> {
    let (code, message) = unanswered(cause);
    let guidance = if nothing_sent {
        NOTHING_SENT_GUIDANCE
    } else {
        RESEND_STOPPED_GUIDANCE
    };
    let updated = db::query!(
        "UPDATE nfse_documents
         SET status = 'incerta', nothing_sent = {nothing_sent},
             last_request_at = CASE WHEN {nothing_sent} THEN NULL ELSE last_request_at END,
             rejection_code = {code}, rejection_message = {message}, rejection_guidance = {guidance},
             last_checked_at = NOW(), revision = revision + 1, updated_at = NOW()
         WHERE firm_id = {firm_id} AND id = {doc_id} AND status = 'enviando' AND revision = {expected_rev}"
    )
    .update()
    .await?;
    if updated == 0 {
        return Err(laravel::abort(409));
    }
    let meta = json!({ "nfse_document_id": doc_id, "nothing_sent": nothing_sent });
    audit_nfse_event(firm_id, actor_id, doc_id, "finance.nfse.stopped_before_sending", meta).await;
    Ok(())
}

/// A lookup is about to leave. An earlier "not found" is no reason to close the attempt until it answers.
pub(super) async fn begin_lookup(firm_id: i64, doc: &StoredDocRow) -> laravel::Result<()> {
    let updated = db::query!(
        "UPDATE nfse_documents SET not_found_confirmed_at = NULL
         WHERE firm_id = {firm_id} AND id = {doc.id} AND status IN ('incerta', 'nao_localizada')
           AND revision = {doc.revision}"
    )
    .update()
    .await?;
    if updated == 0 {
        return Err(laravel::abort(409));
    }
    Ok(())
}

/// The latest lookup clearly found nothing (H3). It counts as evidence for closing the attempt only when it
/// left long enough after the last request: an earlier one can miss a note that is still being created.
/// The refusal of a resend stays on the page, because it says why sending again will not help.
pub(super) async fn mark_not_found(
    firm_id: i64,
    actor_id: i64,
    doc: &StoredDocRow,
    provider: &dyn NfseProvider,
) -> laravel::Result<()> {
    let (code, text) = not_found_note(doc, provider);
    let refused = doc.has_code(CODE_RESEND_REFUSED);
    let guidance = if refused {
        RESEND_REFUSED_NOT_FOUND
    } else {
        text.guidance
    };
    let updated = db::query!(
        "UPDATE nfse_documents
         SET status = 'nao_localizada', rejection_guidance = {guidance},
             rejection_code = CASE WHEN {refused} THEN rejection_code ELSE {code} END,
             rejection_message = CASE WHEN {refused} THEN rejection_message ELSE {text.message} END,
             not_found_confirmed_at = CASE WHEN {doc.is_stale} THEN NOW() END,
             last_checked_at = NOW(), revision = revision + 1, updated_at = NOW()
         WHERE firm_id = {firm_id} AND id = {doc.id} AND status IN ('incerta', 'nao_localizada')
           AND revision = {doc.revision}"
    )
    .update()
    .await?;
    if updated == 0 {
        return Err(laravel::abort(409));
    }
    audit_nfse_event(
        firm_id,
        actor_id,
        doc.id,
        "finance.nfse.not_found_on_lookup",
        json!({ "nfse_document_id": doc.id }),
    )
    .await;
    Ok(())
}

fn not_found_note(doc: &StoredDocRow, provider: &dyn NfseProvider) -> (&'static str, StateText) {
    let environment = NfseEnvironment::from_db(&doc.environment);
    let keeps_nothing = environment == NfseEnvironment::Homologacao
        && provider.test_mode_capability() == TestModeCapability::ValidateOnly;
    if keeps_nothing {
        return (CODE_TEST_KEEPS_NOTHING, provider.not_found_text(environment));
    }
    if doc.nothing_sent {
        return (CODE_NOT_FOUND, NOTHING_SENT_NOT_FOUND);
    }
    (CODE_NOT_FOUND, provider.not_found_text(environment))
}

pub(super) async fn touch_last_checked(firm_id: i64, doc_id: i64, expected_rev: i64) -> laravel::Result<()> {
    let updated = db::query!(
        "UPDATE nfse_documents
         SET last_checked_at = NOW(), revision = revision + 1, updated_at = NOW()
         WHERE firm_id = {firm_id} AND id = {doc_id} AND revision = {expected_rev}"
    )
    .update()
    .await?;
    if updated == 0 {
        return Err(laravel::abort(409));
    }
    Ok(())
}

/// Stores what the authority answered when a lookup did not settle the question. The document is `incerta`
/// afterwards, also when an earlier lookup had found nothing: the latest answer counts, and a note may exist.
/// The caller keeps documents with a known note away from here; the condition on the code only confirms it.
pub(super) async fn note_unclear_lookup(
    firm_id: i64,
    doc: &StoredDocRow,
    code: &str,
    message: &str,
) -> laravel::Result<()> {
    let refused = doc.has_code(CODE_RESEND_REFUSED);
    let updated = db::query!(
        "UPDATE nfse_documents
         SET status = 'incerta', not_found_confirmed_at = NULL,
             rejection_guidance = CASE WHEN {refused} THEN {RESEND_REFUSED_GUIDANCE}
                                       WHEN status = 'incerta' THEN rejection_guidance
                                       WHEN nothing_sent THEN {NOTHING_SENT_GUIDANCE} END,
             rejection_code = CASE WHEN {refused} THEN rejection_code ELSE {code} END,
             rejection_message = CASE WHEN {refused} THEN rejection_message ELSE {message} END,
             last_checked_at = NOW(), revision = revision + 1, updated_at = NOW()
         WHERE firm_id = {firm_id} AND id = {doc.id} AND status IN ('incerta', 'nao_localizada')
           AND COALESCE(rejection_code, '') NOT IN ({CODE_CONFLICT}, {CODE_NOTE_SEEN})
           AND revision = {doc.revision}"
    )
    .update()
    .await?;
    if updated == 0 {
        return Err(laravel::abort(409));
    }
    Ok(())
}
