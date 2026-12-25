use laravel::db::Transaction;

/// What the person answered about the suspension from 20/12 to 20/01 on a criminal deadline (CPP Art. 798-A, #519).
/// NULL on every other deadline, and while nobody answered: the date is then the earlier one.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "ALTER TABLE deadlines
            ADD COLUMN recess_rule TEXT NULL CHECK (recess_rule IN ('suspended','custody','maria_da_penha','urgent'))",
    )
    .statement()
    .await?;
    Ok(())
}
