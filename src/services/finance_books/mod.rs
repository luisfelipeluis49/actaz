//! Budgeting, legal books, accountant exports and tax-document retention (#50).
use laravel::crypt;
use laravel::db::{self, Transaction};
use serde::Serialize;
use serde_json::json;

use crate::support::key_rotation::rotate_column;
use crate::support::lenient_encrypted::{LenientEncrypted, is_placeholder, placeholder_refused};

mod budgets;
mod export;
mod report;
mod retention;

pub use budgets::*;
pub use export::*;
pub use report::*;
pub use retention::*;

/// Whether a tax proceeding is open, and the note about it.
#[derive(Serialize)]
pub struct TaxProceeding {
    pub open: bool,
    pub note: Option<String>,
    /// There is a note, but no key opens it. The form shows an empty field, and saving that keeps the note.
    pub note_unreadable: bool,
}

pub async fn tax_proceeding(firm_id: i64) -> laravel::Result<TaxProceeding> {
    let (open, note) = stored_proceeding(firm_id).await?;
    let read = note.read("firms", firm_id);
    Ok(TaxProceeding {
        open,
        note_unreadable: read.is_err(),
        note: read.ok().flatten().cloned(),
    })
}

async fn stored_proceeding(firm_id: i64) -> laravel::Result<(bool, LenientEncrypted<String>)> {
    db::query!("SELECT finance_tax_proceeding_open,finance_tax_proceeding_note_encrypted FROM firms WHERE id={firm_id}")
        .select_one_as::<(bool, LenientEncrypted<String>)>()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

fn ensure_note(note: &str, required: bool) -> laravel::Result<()> {
    if required && (note.is_empty() || note.chars().count() > 240) {
        return Err(laravel::abort(422));
    }
    if is_placeholder(note) {
        return Err(placeholder_refused());
    }
    Ok(())
}

pub async fn set_tax_proceeding(firm_id: i64, open: bool, note: Option<&str>, user_id: i64) -> laravel::Result<()> {
    let note = note.unwrap_or_default().trim();
    let keeps_unreadable = open && note.is_empty() && stored_proceeding(firm_id).await?.1.is_unreadable();
    let writes_note = open && !keeps_unreadable;
    ensure_note(note, writes_note)?;
    let encrypted_note = writes_note.then(|| crypt::encrypt_string(note)).transpose()?;
    db::transaction(async |tx| {
        lock_firm(tx, firm_id).await?;
        tx.query(
            "UPDATE firms SET finance_tax_proceeding_open=$1,
          finance_tax_proceeding_note_encrypted=CASE WHEN $5 THEN finance_tax_proceeding_note_encrypted ELSE $2 END,
          finance_tax_proceeding_updated_by=$3,updated_at=now() WHERE id=$4",
        )
        .bind(open)
        .bind(encrypted_note)
        .bind(user_id)
        .bind(firm_id)
        .bind(keeps_unreadable)
        .update()
        .await?;
        audit_tx(
            tx,
            firm_id,
            user_id,
            "finance.retention.tax_proceeding_updated",
            "Firm",
            firm_id,
            json!({"kind":"tax_proceeding","open":open,"note_recorded":open}),
        )
        .await
    })
    .await
}

pub async fn rotate_encrypted_fields() -> laravel::Result<u64> {
    db::transaction(async |tx| {
        let client_documents = rotate_column(
            tx,
            "contacts",
            "SELECT id,firm_id,tax_document_encrypted FROM contacts WHERE tax_document_encrypted IS NOT NULL ORDER BY firm_id,id FOR UPDATE",
            "UPDATE contacts SET tax_document_encrypted=$1 WHERE firm_id=$2 AND id=$3",
        )
        .await?;
        let notes = rotate_column(
            tx,
            "firms",
            "SELECT id,id,finance_tax_proceeding_note_encrypted FROM firms WHERE finance_tax_proceeding_note_encrypted IS NOT NULL ORDER BY id FOR UPDATE",
            "UPDATE firms SET finance_tax_proceeding_note_encrypted=$1 WHERE id=$2 AND id=$3",
        )
        .await?;
        Ok(notes + client_documents)
    })
    .await
}

async fn lock_firm(tx: &mut Transaction<'_>, firm_id: i64) -> laravel::Result<()> {
    tx.query("SELECT id FROM firms WHERE id=$1 FOR UPDATE")
        .bind(firm_id)
        .select_as::<(i64,)>()
        .await?
        .first()
        .ok_or_else(|| laravel::abort(404))?;
    Ok(())
}

async fn audit_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    user_id: i64,
    action: &str,
    subject_type: &str,
    subject_id: i64,
    metadata: serde_json::Value,
) -> laravel::Result<()> {
    tx.query(
        "INSERT INTO activity_log(firm_id,user_id,action,subject_type,subject_id,metadata,created_at)
        VALUES($1,$2,$3,$4,$5,$6,now())",
    )
    .bind(firm_id)
    .bind(user_id)
    .bind(action)
    .bind(subject_type)
    .bind(subject_id)
    .bind(metadata)
    .insert()
    .await?;
    Ok(())
}
