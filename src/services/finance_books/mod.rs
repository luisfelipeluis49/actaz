//! Budgeting, legal books, accountant exports and tax-document retention (#50).
use laravel::crypt::{self, Encrypted};
use laravel::db::{self, Transaction};
use serde_json::json;

mod budgets;
mod export;
mod report;
mod retention;

pub use budgets::*;
pub use export::*;
pub use report::*;
pub use retention::*;

pub async fn tax_proceeding(firm_id: i64) -> laravel::Result<(bool, Option<String>)> {
    let (open, note) = db::query!(
        "SELECT finance_tax_proceeding_open,finance_tax_proceeding_note_encrypted FROM firms WHERE id={firm_id}"
    )
    .select_one_as::<(bool, Option<Encrypted<String>>)>()
    .await?
    .ok_or_else(|| laravel::abort(404))?;
    Ok((open, note.map(|value| value.as_str().to_owned())))
}

pub async fn set_tax_proceeding(firm_id: i64, open: bool, note: Option<&str>, user_id: i64) -> laravel::Result<()> {
    if open && note.is_none_or(|value| value.trim().is_empty() || value.chars().count() > 240) {
        return Err(laravel::abort(422));
    }
    let encrypted_note = if open {
        Some(crypt::encrypt_string(note.unwrap_or_default().trim())?)
    } else {
        None
    };
    db::transaction(async |tx| {
        lock_firm(tx, firm_id).await?;
        tx.query(
            "UPDATE firms SET finance_tax_proceeding_open=$1,finance_tax_proceeding_note_encrypted=$2,
          finance_tax_proceeding_updated_by=$3,updated_at=now() WHERE id=$4",
        )
        .bind(open)
        .bind(encrypted_note)
        .bind(user_id)
        .bind(firm_id)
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
        let contacts = tx.query("SELECT id,firm_id,tax_document_encrypted FROM contacts WHERE tax_document_encrypted IS NOT NULL ORDER BY firm_id,id FOR UPDATE")
            .select_as::<(i64,i64,Encrypted<String>)>().await?;
        let mut client_documents = 0;
        for (id,firm_id,document) in contacts {
            if document.uses_previous_key() {
                tx.query("UPDATE contacts SET tax_document_encrypted=$1 WHERE firm_id=$2 AND id=$3")
                    .bind(crypt::encrypt_string(document.as_str())?).bind(firm_id).bind(id).update().await?;
                client_documents += 1;
            }
        }
        let rows = tx
            .query("SELECT id,finance_tax_proceeding_note_encrypted FROM firms WHERE finance_tax_proceeding_note_encrypted IS NOT NULL ORDER BY id FOR UPDATE")
            .select_as::<(i64, Encrypted<String>)>()
            .await?;
        let mut count = 0;
        for (firm_id, note) in rows {
            if note.uses_previous_key() {
                let encrypted = crypt::encrypt_string(note.as_str())?;
                tx.query("UPDATE firms SET finance_tax_proceeding_note_encrypted=$1 WHERE id=$2")
                    .bind(encrypted)
                    .bind(firm_id)
                    .update()
                    .await?;
                count += 1;
            }
        }
        Ok(count + client_documents)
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
