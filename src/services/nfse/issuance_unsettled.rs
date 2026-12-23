//! Transitions that leave a document unsettled: `incerta`, `nao_localizada`, and identity conflicts,
//! each guarded by `revision` (B1, H3) (#439, ADR 0086).

use laravel::{crypt, db};
use serde_json::json;

use crate::models::record_activity;

use super::contract::StateText;
use super::issuance_finalize::audit_nfse_event;
use super::issuance_queries::{STALE_INFLIGHT_SECS, StoredDocRow};
use super::provider::{AuthorizedNote, NfseEnvironment, NfseProvider, NfseTransportError, TestModeCapability};
use super::state_notes::{
    CODE_NOT_FOUND, CODE_NOTE_SEEN, CODE_TEST_KEEPS_NOTHING, NOTHING_SENT_GUIDANCE, NOTHING_SENT_NOT_FOUND,
    RESEND_STOPPED_GUIDANCE, unanswered,
};

pub(super) async fn mark_uncertain(
    firm_id: i64,
    doc_id: i64,
    expected_rev: i64,
    actor_id: i64,
    code: Option<&str>,
    message: Option<&str>,
) -> laravel::Result<()> {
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

/// The latest lookup clearly found nothing (H3). It counts as evidence for closing the attempt only when it
/// came long enough after the last request: an earlier one can miss a note that is still being created.
pub(super) async fn mark_not_found(
    firm_id: i64,
    actor_id: i64,
    doc: &StoredDocRow,
    provider: &dyn NfseProvider,
) -> laravel::Result<()> {
    let (code, text) = not_found_note(doc, provider);
    let (msg, guidance) = (text.message, text.guidance);
    let updated = db::query!(
        "UPDATE nfse_documents
         SET status = 'nao_localizada', rejection_code = {code},
             rejection_message = {msg}, rejection_guidance = {guidance},
             not_found_confirmed_at = CASE
                 WHEN COALESCE(last_request_at, updated_at)
                     < NOW() - make_interval(secs => {STALE_INFLIGHT_SECS}::double precision) THEN NOW()
             END,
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

/// Keeps the document in `incerta` when the note found on the authority does not match our invoice,
/// while STILL storing the returned XML and access key encrypted so no authorized answer is discarded (B1, #4).
#[allow(clippy::too_many_arguments)]
pub(super) async fn mark_identity_conflict(
    firm_id: i64,
    doc_id: i64,
    expected_rev: i64,
    actor_id: i64,
    note: &AuthorizedNote,
    detail: &str,
    provider: &dyn NfseProvider,
) -> laravel::Result<()> {
    let enc_xml = crypt::encrypt_string(&note.xml)?;
    let (access_key, nfse_number) = (note.access_key.as_deref(), note.nfse_number.as_deref());
    let issued_at = note.issued_at;
    let guidance = provider.texts().identity_conflict_guidance;
    let updated = db::query!(
        "UPDATE nfse_documents
         SET status = 'incerta', not_found_confirmed_at = NULL,
             access_key = COALESCE({access_key}, access_key),
             nfse_number = COALESCE({nfse_number}, nfse_number),
             issued_at = COALESCE({issued_at}, issued_at),
             authorized_xml_encrypted = {enc_xml},
             rejection_code = 'CONFLITO_NOTA',
             rejection_message = {detail}, rejection_guidance = {guidance},
             last_checked_at = NOW(), revision = revision + 1, updated_at = NOW()
         WHERE firm_id = {firm_id} AND id = {doc_id} AND status IN ('enviando', 'incerta', 'nao_localizada')
           AND revision = {expected_rev}"
    )
    .update()
    .await?;
    if updated == 0 {
        return Err(laravel::abort(409));
    }
    let meta = json!({ "nfse_document_id": doc_id });
    audit_nfse_event(firm_id, actor_id, doc_id, "finance.nfse.identity_conflict", meta).await;
    Ok(())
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
/// A known identity conflict keeps its own explanation. A note seen under this number ends `nothing_sent`,
/// which would let an administrator close the attempt as harmless.
pub(super) async fn note_unclear_lookup(
    firm_id: i64,
    doc_id: i64,
    expected_rev: i64,
    code: &str,
    message: &str,
) -> laravel::Result<()> {
    let note_seen = code == CODE_NOTE_SEEN;
    let updated = db::query!(
        "UPDATE nfse_documents
         SET status = 'incerta', not_found_confirmed_at = NULL, nothing_sent = nothing_sent AND NOT {note_seen},
             rejection_guidance = CASE WHEN rejection_code = 'CONFLITO_NOTA' THEN rejection_guidance
                                       WHEN nothing_sent AND {note_seen} THEN NULL
                                       WHEN status = 'incerta' THEN rejection_guidance
                                       WHEN nothing_sent THEN {NOTHING_SENT_GUIDANCE} END,
             rejection_code = CASE WHEN rejection_code = 'CONFLITO_NOTA' THEN rejection_code ELSE {code} END,
             rejection_message = CASE WHEN rejection_code = 'CONFLITO_NOTA' THEN rejection_message ELSE {message} END,
             last_checked_at = NOW(), revision = revision + 1, updated_at = NOW()
         WHERE firm_id = {firm_id} AND id = {doc_id} AND status IN ('incerta', 'nao_localizada')
           AND revision = {expected_rev}"
    )
    .update()
    .await?;
    if updated == 0 {
        return Err(laravel::abort(409));
    }
    Ok(())
}
