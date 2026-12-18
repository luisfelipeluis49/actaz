use laravel::db;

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
        .select_as::<(i64, i64, laravel::crypt::Encrypted<String>, Option<laravel::crypt::Encrypted<String>>)>()
        .await?;
    for (firm_id, id, title, notes) in rows {
        let title_new = if title.uses_previous_key() {
            changed += 1;
            Some(laravel::crypt::encrypt_string(title.as_str())?)
        } else {
            None
        };
        let notes_new = match notes.filter(|value| value.uses_previous_key()) {
            Some(value) => {
                changed += 1;
                Some(laravel::crypt::encrypt_string(value.as_str())?)
            }
            None => None,
        };
        if title_new.is_none() && notes_new.is_none() {
            continue;
        }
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
    let mut changed = 0_u64;
    let events = tx
        .query("SELECT firm_id, id, reason_encrypted FROM document_obligation_events WHERE reason_encrypted IS NOT NULL ORDER BY firm_id, id FOR UPDATE")
        .select_as::<(i64, i64, laravel::crypt::Encrypted<String>)>()
        .await?;
    for (firm_id, id, reason) in events {
        if reason.uses_previous_key() {
            let rewrapped = laravel::crypt::encrypt_string(reason.as_str())?;
            tx.query("UPDATE document_obligation_events SET reason_encrypted = $1 WHERE firm_id = $2 AND id = $3")
                .bind(rewrapped)
                .bind(firm_id)
                .bind(id)
                .update()
                .await?;
            changed += 1;
        }
    }
    Ok(changed)
}
