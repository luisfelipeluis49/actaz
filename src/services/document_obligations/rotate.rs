use laravel::db;

use crate::support::key_rotation::{rewrap, rotate_column};

/// Re-wraps the encrypted titles, notes and event reasons that were sealed under the previous `APP_KEY`
/// (`sealed:rotate-keys`, ADR 0067). Runs in one transaction, under row locks.
pub async fn rotate_encrypted_fields() -> laravel::Result<u64> {
    db::transaction(async |tx| {
        let mut changed = rotate_obligations(tx).await?;
        changed += rotate_obligation_events(tx).await?;
        Ok::<_, laravel::Error>(changed)
    })
    .await
}

async fn rotate_obligations(tx: &mut db::Transaction<'_>) -> laravel::Result<u64> {
    let mut changed = 0_u64;
    let rows = tx
        .query("SELECT firm_id, id, title_encrypted, notes_encrypted FROM document_obligations ORDER BY firm_id, id FOR UPDATE")
        .select_as::<(i64, i64, String, Option<String>)>()
        .await?;
    for (firm_id, id, title, notes) in rows {
        let title_new = rewrap("document_obligations", id, Some(&title))?;
        let notes_new = rewrap("document_obligations", id, notes.as_deref())?;
        if title_new.is_none() && notes_new.is_none() {
            continue;
        }
        changed += u64::from(title_new.is_some()) + u64::from(notes_new.is_some());
        // COALESCE keeps the stored ciphertext of the column that did not need a rewrap.
        tx.query("UPDATE document_obligations SET title_encrypted = COALESCE($1, title_encrypted), notes_encrypted = COALESCE($2, notes_encrypted) WHERE firm_id = $3 AND id = $4")
            .bind(title_new)
            .bind(notes_new)
            .bind(firm_id)
            .bind(id)
            .update()
            .await?;
    }
    Ok(changed)
}

async fn rotate_obligation_events(tx: &mut db::Transaction<'_>) -> laravel::Result<u64> {
    rotate_column(
        tx,
        "document_obligation_events",
        "SELECT id, firm_id, reason_encrypted FROM document_obligation_events WHERE reason_encrypted IS NOT NULL ORDER BY firm_id, id FOR UPDATE",
        "UPDATE document_obligation_events SET reason_encrypted = $1 WHERE firm_id = $2 AND id = $3",
    )
    .await
}
