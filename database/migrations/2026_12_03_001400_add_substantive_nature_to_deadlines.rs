use laravel::db::AnyTransaction;

/// Judicial vs extrajudicial substantive deadlines (#98, item 2). Nullable: existing rows (and every procedural
/// deadline) stay NULL, which the engine reads as judicial, so no stored date moves.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("deadlines", |table| {
            table.string("substantive_nature").length(20).nullable();
        })
        .await
}
