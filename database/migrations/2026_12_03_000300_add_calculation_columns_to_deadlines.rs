use laravel::db::AnyTransaction;

/// Deadline engine inputs and calculation trail (#24). Every column is nullable or defaulted so existing rows,
/// `DeadlineFactory`, and other branches keep working.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("deadlines", |table| {
            table.string("trigger_kind").nullable();
            table.date("trigger_date").nullable();
            table.integer("length").nullable();
            table.string("unit").nullable();
            table.string("doubled_reason").nullable();
            table.string("court_ref").nullable();
            table.jsonb("calculation").nullable();
            table.integer("soft_offset_days").default(2);
        })
        .await
}
