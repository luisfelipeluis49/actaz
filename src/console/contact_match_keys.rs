use laravel::console::{Console, command};

/// Idempotently populates `contact_match_keys` for every contact across all firms (#174).
#[command("contacts:backfill-match-keys")]
pub async fn backfill(console: &mut Console) -> laravel::Result<()> {
    let (firms, contacts) = crate::services::contact_match_keys::backfill_all_firms().await?;
    console.success(format!("{contacts} contatos reindexados em {firms} escritórios."));
    Ok(())
}
