use laravel::db::Transaction;

/// An administrator may hide the first steps of the start page (#519); each one hides them for herself or himself.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query("ALTER TABLE firm_user ADD COLUMN first_steps_hidden_at TIMESTAMPTZ")
        .statement()
        .await?;
    Ok(())
}
