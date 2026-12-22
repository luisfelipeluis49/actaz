use laravel::crypt;
use laravel::db::Transaction;

/// Unwraps one encryption layer when `raw` decrypts to a valid ciphertext
/// (i.e. `decrypt_string(raw)` succeeds and `decrypt_string(&once)` also succeeds).
fn unwrap_if_double_encrypted(raw: &str) -> Option<String> {
    let once = crypt::decrypt_string(raw).ok()?;
    crypt::decrypt_string(&once).ok()?;
    Some(once)
}

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    let rows: Vec<(i64, i64, String, Option<String>)> = tx
        .query("SELECT id, firm_id, label_encrypted, review_notes_encrypted FROM document_requirements")
        .select_as()
        .await?;

    for (id, firm_id, label_raw, notes_raw) in rows {
        let new_label = unwrap_if_double_encrypted(&label_raw);
        let new_notes = notes_raw.as_deref().and_then(unwrap_if_double_encrypted);
        if new_label.is_none() && new_notes.is_none() {
            continue;
        }
        tx.query(
            "UPDATE document_requirements
             SET label_encrypted = COALESCE($1, label_encrypted),
                 review_notes_encrypted = COALESCE($2, review_notes_encrypted)
             WHERE firm_id = $3 AND id = $4",
        )
        .bind(new_label)
        .bind(new_notes)
        .bind(firm_id)
        .bind(id)
        .update()
        .await?;
    }
    Ok(())
}
