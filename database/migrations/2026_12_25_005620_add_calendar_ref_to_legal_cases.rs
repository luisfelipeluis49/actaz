use laravel::db::Transaction;

/// The court calendar a person chose for the case (#519): `J.TR/unit`, or the bare `J.TR` when the place is not one of
/// the known units. NULL while nobody was asked: the comarca written on the case then decides, if it is a known one.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query("ALTER TABLE legal_cases ADD COLUMN calendar_ref TEXT NULL")
        .statement()
        .await?;
    Ok(())
}
