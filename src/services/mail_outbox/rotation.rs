use laravel::db::{self, Transaction};

use crate::support::key_rotation::rewrap;

#[derive(db::FromRow)]
struct OutboxEncryptedRow {
    id: i64,
    firm_id: i64,
    recipient_email_encrypted: String,
    subject_encrypted: String,
    body_encrypted: String,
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
    let email = rewrap("mail_outbox", row.id, Some(&row.recipient_email_encrypted))?;
    let subject = rewrap("mail_outbox", row.id, Some(&row.subject_encrypted))?;
    let body = rewrap("mail_outbox", row.id, Some(&row.body_encrypted))?;
    if email.is_none() && subject.is_none() && body.is_none() {
        return Ok(false);
    }
    tx.query(
        "UPDATE mail_outbox
         SET recipient_email_encrypted = COALESCE($1, recipient_email_encrypted),
             subject_encrypted = COALESCE($2, subject_encrypted),
             body_encrypted = COALESCE($3, body_encrypted)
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
