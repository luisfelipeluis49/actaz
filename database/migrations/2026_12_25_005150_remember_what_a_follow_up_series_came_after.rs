use laravel::db::Transaction;

/// A new matter of a known contact starts reminders too (#519). The two numbers tell the sweep which entries and cases
/// are older than the series. `NULL` for a series that began with the contact. No foreign keys: a number is only compared.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query("ALTER TABLE follow_ups ADD COLUMN after_interaction_id BIGINT, ADD COLUMN after_case_id BIGINT")
        .statement()
        .await?;
    Ok(())
}
