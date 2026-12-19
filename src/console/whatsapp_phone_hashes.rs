use laravel::console::{Console, command};

/// Idempotently recomputes keyed WhatsApp `phone_hash` blind indexes for threads and webhook events (#228).
#[command("whatsapp:recompute-phone-hashes")]
pub async fn recompute_phone_hashes(console: &mut Console) -> laravel::Result<()> {
    let (threads, events) = crate::services::whatsapp::retention::recompute_phone_hashes().await?;
    console.success(format!(
        "{threads} conversas e {events} eventos de webhook do WhatsApp reindexados."
    ));
    Ok(())
}
