use laravel::crypt::Encrypted;
use laravel::model::{model, update};
use laravel::stream::TryStreamExt;
use laravel::time::Timestamp;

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
    let mut rows = MarketingInquiry::query().lazy_by_id(100);
    let mut rotated = 0;
    while let Some(mut inquiry) = rows.try_next().await? {
        let stale = inquiry.name_encrypted.uses_previous_key()
            || inquiry.email_encrypted.uses_previous_key()
            || inquiry
                .phone_encrypted
                .as_ref()
                .is_some_and(Encrypted::uses_previous_key)
            || inquiry.message_encrypted.uses_previous_key();
        if !stale {
            continue;
        }
        let name = inquiry.name_encrypted.as_str().to_owned();
        let email = inquiry.email_encrypted.as_str().to_owned();
        let phone = inquiry.phone_encrypted.as_deref().cloned();
        let message = inquiry.message_encrypted.as_str().to_owned();
        update!(inquiry {
            name_encrypted: name,
            email_encrypted: email,
            phone_encrypted: phone,
            message_encrypted: message,
        })
        .await?;
        rotated += 1;
    }
    Ok(rotated)
}
