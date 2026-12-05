use laravel::console::{Console, command};

#[command("finance:retry-receipt-deletions")]
pub async fn retry(console: &mut Console) -> laravel::Result<()> {
    let deleted = crate::services::case_expenses::retry_receipt_storage_deletions().await?;
    console.info(format!("{deleted} comprovantes removidos do armazenamento."));
    Ok(())
}
