use laravel::db::AnyTransaction;

/// Marks a court-calendar holiday that is also a civil holiday under state or municipal law (owner decision
/// 2026-12-03, follow-up to #98 item 2). Only such a day extends an extrajudicial substantive deadline (Código Civil
/// Art. 132 §1º). Nullable: existing rows keep NULL, read as "court-only", which is the earlier date.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("calendar_entries", |table| {
            table.boolean("civil_holiday").nullable();
        })
        .await
}
