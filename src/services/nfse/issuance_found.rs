//! Stores what the authority showed about a note, whatever happened to its document since the request left
//! (#459, ADR 0086).
//!
//! Every other transition needs the revision it started from. A note does not: it exists, even when somebody
//! closed the attempt or sent it again in the meantime. So the document is read under the locks (first the
//! invoice, then the document), and its state of now decides where the note goes. A note is never only logged.

use laravel::crypt;
use laravel::db::{self, Transaction};
use serde_json::json;

use crate::models::deadline_workflow::invalid;

use super::contract::{ComparedAmounts, StateText};
use super::issuance_close::AttemptRef;
use super::issuance_finalize::{audit_nfse_event, sync_authorized_to_invoice_tx};
use super::issuance_found_place::{FoundDocRow, Place, choose_place, lock_found_doc_tx};
use super::provider::{AuthorizedNote, NfseProvider};
use super::state_notes::{CODE_CONFLICT, CODE_MISSING_ISSUE_DATE, CODE_NOTE_SEEN, note_seen_guidance};

/// What the authority showed for the number of one attempt.
pub(super) enum Finding<'a> {
    /// The note of this attempt: number, issuer, client and amount match.
    Ours(&'a AuthorizedNote),
    /// A note under this number that does not match, and in what.
    Foreign { note: &'a AuthorizedNote, detail: &'a str },
    /// A note that could not be read, chosen or fetched.
    Seen { number: Option<&'a str>, message: &'a str },
}

impl Finding<'_> {
    pub(super) fn number(&self) -> Option<&str> {
        match self {
            Self::Ours(note) | Self::Foreign { note, .. } => note.nfse_number.as_deref(),
            Self::Seen { number, .. } => *number,
        }
    }

    pub(super) fn access_key(&self) -> Option<&str> {
        match self {
            Self::Ours(note) | Self::Foreign { note, .. } => note.access_key.as_deref(),
            Self::Seen { .. } => None,
        }
    }
}

pub(super) struct FoundNote<'a> {
    pub attempt: AttemptRef,
    pub actor_id: i64,
    pub finding: Finding<'a>,
    pub provider: &'a dyn NfseProvider,
}

/// `true` when the document is `autorizada` with this note afterwards.
pub(super) async fn store_found_note(found: &FoundNote<'_>) -> laravel::Result<bool> {
    let saved = db::transaction(async |tx| store_tx(tx, found, true).await).await;
    let (doc, place) = match saved {
        Ok(stored) => stored,
        Err(error) => {
            store_without_invoice(found).await;
            return Err(error);
        }
    };
    audit_found_note(found, &doc, &place).await;
    match place {
        Place::AnotherNoteStored => Err(another_note(found)),
        Place::Authorized { .. } => Ok(true),
        Place::Conflict { .. } | Place::Seen | Place::Known => Ok(false),
    }
}

/// The invoice could not take the note. The document alone still does, so an answer is never lost.
async fn store_without_invoice(found: &FoundNote<'_>) {
    if let Err(error) = db::transaction(async |tx| store_tx(tx, found, false).await).await {
        let AttemptRef {
            firm_id,
            invoice_id,
            document_id,
        } = found.attempt;
        tracing::error!(
            firm_id,
            invoice_id,
            document_id,
            "CRITICAL: failed to store an NFS-e returned by the authority: {error}"
        );
    }
}

async fn store_tx(
    tx: &mut Transaction<'_>,
    found: &FoundNote<'_>,
    fill_invoice: bool,
) -> laravel::Result<(FoundDocRow, Place)> {
    let doc = lock_found_doc_tx(tx, found.attempt).await?;
    let place = choose_place(&doc, &found.finding);
    match (&place, &found.finding) {
        (Place::Authorized { mirror_is_set }, Finding::Ours(note)) => {
            let fill = fill_invoice && doc.is_production() && !mirror_is_set;
            store_authorized_tx(tx, found, &doc, note, *mirror_is_set, fill).await?;
        }
        (Place::Conflict { detail, guidance }, Finding::Ours(note) | Finding::Foreign { note, .. }) => {
            let guidance = guidance.unwrap_or(found.provider.texts().identity_conflict_guidance);
            store_conflict_tx(tx, found.attempt, &doc, note, (detail, guidance)).await?;
        }
        (Place::Seen, Finding::Seen { number, message }) => {
            store_seen_tx(tx, found.attempt, &doc, *number, message).await?;
        }
        _ => touch_tx(tx, found.attempt).await?,
    }
    Ok((doc, place))
}

/// The date the provider already read, or else the one written in the note. Never an invented one.
fn readable_issue_date(note: &AuthorizedNote, provider: &dyn NfseProvider) -> Option<String> {
    note.issued_on_date
        .clone()
        .or_else(|| provider.issued_on_date_from_xml(&note.xml))
}

/// Without a readable date the note is stored and the invoice waits for the date (M4).
async fn store_authorized_tx(
    tx: &mut Transaction<'_>,
    found: &FoundNote<'_>,
    doc: &FoundDocRow,
    note: &AuthorizedNote,
    mirror_is_set: bool,
    fill_invoice: bool,
) -> laravel::Result<()> {
    let enc_xml = crypt::encrypt_string(&note.xml)?;
    let issued_on = readable_issue_date(note, found.provider);
    let waits_for_date = doc.is_production() && issued_on.is_none() && !mirror_is_set;
    let text = waits_for_date.then_some(found.provider.texts().missing_issue_date);
    let amounts = found.provider.compared_amounts(&note.xml);
    mark_authorized_tx(tx, found.attempt, note, (&enc_xml, amounts), text).await?;
    let (true, Some(date)) = (fill_invoice, issued_on) else {
        return Ok(());
    };
    let number = note.nfse_number.as_deref().or(note.access_key.as_deref());
    let AttemptRef {
        firm_id, invoice_id, ..
    } = found.attempt;
    sync_authorized_to_invoice_tx(tx, firm_id, invoice_id, number, &date, &enc_xml).await
}

/// Everything an earlier closing left on the document is cleared: it said that there was no note.
async fn mark_authorized_tx(
    tx: &mut Transaction<'_>,
    attempt: AttemptRef,
    note: &AuthorizedNote,
    (enc_xml, amounts): (&str, ComparedAmounts),
    waiting: Option<StateText>,
) -> laravel::Result<()> {
    tx.query(
        "UPDATE nfse_documents
         SET status = 'autorizada', access_key = $1, nfse_number = $2, issued_at = $3,
             authorized_xml_encrypted = $4, rejection_code = $5, rejection_message = $6, rejection_guidance = $7,
             nothing_sent = FALSE, not_found_confirmed_at = NULL, reopened_late = FALSE,
             cancelled_at = NULL, cancelled_by_user_id = NULL, cancellation_reason_encrypted = NULL,
             note_total_cents = $8, note_iss_cents = $9,
             last_checked_at = NOW(), revision = revision + 1, updated_at = NOW()
         WHERE firm_id = $10 AND id = $11",
    )
    .bind(note.access_key.as_deref())
    .bind(note.nfse_number.as_deref())
    .bind(note.issued_at)
    .bind(enc_xml)
    .bind(waiting.map(|_| CODE_MISSING_ISSUE_DATE))
    .bind(waiting.map(|text| text.message))
    .bind(waiting.map(|text| text.guidance))
    .bind(amounts.total)
    .bind(amounts.iss)
    .bind(attempt.firm_id)
    .bind(attempt.document_id)
    .update()
    .await?;
    Ok(())
}

/// The note stays open for a person to explain, with its XML stored encrypted (B1, #4).
async fn store_conflict_tx(
    tx: &mut Transaction<'_>,
    attempt: AttemptRef,
    doc: &FoundDocRow,
    note: &AuthorizedNote,
    (detail, guidance): (&str, &str),
) -> laravel::Result<()> {
    let enc_xml = crypt::encrypt_string(&note.xml)?;
    tx.query(
        "UPDATE nfse_documents
         SET status = 'incerta', access_key = COALESCE($1, access_key), nfse_number = COALESCE($2, nfse_number),
             issued_at = COALESCE($3, issued_at), authorized_xml_encrypted = $4,
             rejection_code = $5, rejection_message = $6, rejection_guidance = $7,
             nothing_sent = FALSE, not_found_confirmed_at = NULL, reopened_late = $8,
             cancelled_at = NULL, cancelled_by_user_id = NULL, cancellation_reason_encrypted = NULL,
             last_checked_at = NOW(), revision = revision + 1, updated_at = NOW()
         WHERE firm_id = $9 AND id = $10",
    )
    .bind(note.access_key.as_deref())
    .bind(note.nfse_number.as_deref())
    .bind(note.issued_at)
    .bind(enc_xml)
    .bind(CODE_CONFLICT)
    .bind(detail)
    .bind(guidance)
    .bind(doc.comes_late())
    .bind(attempt.firm_id)
    .bind(attempt.document_id)
    .update()
    .await?;
    Ok(())
}

async fn store_seen_tx(
    tx: &mut Transaction<'_>,
    attempt: AttemptRef,
    doc: &FoundDocRow,
    number: Option<&str>,
    message: &str,
) -> laravel::Result<()> {
    tx.query(
        "UPDATE nfse_documents
         SET status = 'incerta', nfse_number = COALESCE($1, nfse_number),
             rejection_code = $2, rejection_message = $3, rejection_guidance = $4,
             nothing_sent = FALSE, not_found_confirmed_at = NULL, reopened_late = $5,
             cancelled_at = NULL, cancelled_by_user_id = NULL, cancellation_reason_encrypted = NULL,
             last_checked_at = NOW(), revision = revision + 1, updated_at = NOW()
         WHERE firm_id = $6 AND id = $7",
    )
    .bind(number)
    .bind(CODE_NOTE_SEEN)
    .bind(message)
    .bind(note_seen_guidance(doc.is_production()))
    .bind(doc.comes_late())
    .bind(attempt.firm_id)
    .bind(attempt.document_id)
    .update()
    .await?;
    Ok(())
}

/// Nothing new. The revision stays, because a request about this document may be under way.
async fn touch_tx(tx: &mut Transaction<'_>, attempt: AttemptRef) -> laravel::Result<()> {
    tx.query("UPDATE nfse_documents SET last_checked_at = NOW() WHERE firm_id = $1 AND id = $2")
        .bind(attempt.firm_id)
        .bind(attempt.document_id)
        .update()
        .await?;
    Ok(())
}

async fn audit_found_note(found: &FoundNote<'_>, doc: &FoundDocRow, place: &Place) {
    let AttemptRef {
        firm_id,
        invoice_id,
        document_id,
    } = found.attempt;
    let mut meta = json!({ "invoice_id": invoice_id, "nfse_document_id": document_id, "environment": doc.environment });
    if doc.is_closed() {
        meta["reopened_from"] = json!(doc.status);
    }
    let action = match place {
        Place::Known => return,
        Place::Authorized { .. } => "finance.nfse.authorized",
        Place::Conflict { .. } => "finance.nfse.identity_conflict",
        Place::Seen => "finance.nfse.note_seen",
        Place::AnotherNoteStored => {
            meta["found_nfse_number"] = json!(found.finding.number());
            meta["found_access_key"] = json!(found.finding.access_key());
            "finance.nfse.another_note_found"
        }
    };
    audit_nfse_event(firm_id, found.actor_id, document_id, action, meta).await;
}

/// The document already holds a settled note, which another one must not overwrite.
fn another_note(found: &FoundNote<'_>) -> laravel::Error {
    let name = found
        .finding
        .number()
        .or(found.finding.access_key())
        .unwrap_or_default();
    let message = format!(
        "A autoridade fiscal também tem a nota {name} para esta tentativa, diferente da que está salva. Confira as duas no portal."
    );
    invalid("nfse", &message)
}
