use laravel::crypt::{self, Encrypted};
use laravel::db::{self, Transaction};

#[derive(db::FromRow)]
struct OutboxEncryptedRow {
    id: i64,
    firm_id: i64,
    recipient_email_encrypted: Encrypted<String>,
    subject_encrypted: Encrypted<String>,
    body_encrypted: Encrypted<String>,
}

/// Re-encrypts `mail_outbox` ciphertexts still under a key in `APP_PREVIOUS_KEYS`.
pub async fn rotate_encrypted_fields() -> laravel::Result<u64> {
    db::transaction(async |tx| rotate_batches(tx).await).await
}

async fn rotate_batches(tx: &mut Transaction<'_>) -> laravel::Result<u64> {
    let mut after_id = 0_i64;
    let mut rotated = 0_u64;
    loop {
        let rows = tx
            .query(
                "SELECT id, firm_id, recipient_email_encrypted, subject_encrypted, body_encrypted
                 FROM mail_outbox
                 WHERE id > $1
                 ORDER BY id ASC
                 LIMIT 100
                 FOR UPDATE",
            )
            .bind(after_id)
            .select_as::<OutboxEncryptedRow>()
            .await?;
        if rows.is_empty() {
            return Ok(rotated);
        }
        for row in rows {
            after_id = row.id;
            if rotate_row(tx, row).await? {
                rotated += 1;
            }
        }
    }
}

async fn rotate_row(tx: &mut Transaction<'_>, row: OutboxEncryptedRow) -> laravel::Result<bool> {
    let stale = row.recipient_email_encrypted.uses_previous_key()
        || row.subject_encrypted.uses_previous_key()
        || row.body_encrypted.uses_previous_key();
    if !stale {
        return Ok(false);
    }
    let email = crypt::encrypt_string(row.recipient_email_encrypted.as_str())?;
    let subject = crypt::encrypt_string(row.subject_encrypted.as_str())?;
    let body = crypt::encrypt_string(row.body_encrypted.as_str())?;
    tx.query(
        "UPDATE mail_outbox
         SET recipient_email_encrypted = $1, subject_encrypted = $2, body_encrypted = $3
         WHERE firm_id = $4 AND id = $5",
    )
    .bind(email)
    .bind(subject)
    .bind(body)
    .bind(row.firm_id)
    .bind(row.id)
    .update()
    .await?;
    Ok(true)
}
