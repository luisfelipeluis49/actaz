use laravel::crypt::Encrypted;
use laravel::db::{self, Transaction};
use laravel::model::model;
use laravel::time::Timestamp;

use crate::support::key_rotation::rewrap;

/// Commercial demo request submitted through the ActaZ marketing website (`/contato-comercial`, #210).
///
/// Platform-level table (no `firm_id`). Personal contact details and free-text messages are encrypted
/// at rest with `APP_KEY` and skipped during serialization.
#[model(table = "marketing_inquiries")]
pub struct MarketingInquiry {
    pub id: i64,
    #[serde(skip)]
    pub name_encrypted: Encrypted<String>,
    #[serde(skip)]
    pub email_encrypted: Encrypted<String>,
    #[serde(skip)]
    pub phone_encrypted: Option<Encrypted<String>>,
    #[serde(skip)]
    pub message_encrypted: Encrypted<String>,
    pub firm_name: Option<String>,
    pub team_size: Option<String>,
    pub consent_text_version: String,
    pub consented_at: Timestamp,
    pub created_at: Timestamp,
}

/// Re-encrypts `marketing_inquiries` rows still sealed under a previous `APP_KEY` (ADR 0014).
pub async fn rotate_encrypted_fields() -> laravel::Result<u64> {
    db::transaction(async |tx| {
        let rows = tx
            .query(
                "SELECT id, name_encrypted, email_encrypted, phone_encrypted, message_encrypted
                 FROM marketing_inquiries ORDER BY id FOR UPDATE",
            )
            .select_as::<(i64, String, String, Option<String>, String)>()
            .await?;
        let mut rotated = 0;
        for (id, name, email, phone, message) in rows {
            let columns = [Some(&name), Some(&email), phone.as_ref(), Some(&message)];
            rotated += u64::from(rotate_inquiry(tx, id, columns).await?);
        }
        Ok(rotated)
    })
    .await
}

/// Name, e-mail, phone and message of one inquiry. Returns whether one of them was under a previous key.
async fn rotate_inquiry(tx: &mut Transaction<'_>, id: i64, columns: [Option<&String>; 4]) -> laravel::Result<bool> {
    let mut rewrapped = Vec::with_capacity(columns.len());
    for column in columns {
        rewrapped.push(rewrap("marketing_inquiries", id, column.map(String::as_str))?);
    }
    if rewrapped.iter().all(Option::is_none) {
        return Ok(false);
    }
    let mut update = tx.query(
        "UPDATE marketing_inquiries
         SET name_encrypted = COALESCE($1, name_encrypted), email_encrypted = COALESCE($2, email_encrypted),
             phone_encrypted = COALESCE($3, phone_encrypted), message_encrypted = COALESCE($4, message_encrypted)
         WHERE id = $5",
    );
    for value in rewrapped {
        update = update.bind(value);
    }
    update.bind(id).update().await?;
    Ok(true)
}
