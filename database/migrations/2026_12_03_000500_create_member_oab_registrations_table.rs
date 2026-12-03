use laravel::db::AnyTransaction;

/// Lawyers' OAB registrations (#27, spike 0007 draft 2). A lawyer may hold a principal registration and
/// supplementary ones in other sections (Lei 8.906/1994, Art. 10 §2º); DJEN identifies lawyers by (number, state).
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("member_oab_registrations", |table| {
            table.id();
            table.foreign_id("firm_id").constrained().cascade_on_delete();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.string("number").length(16);
            table.string("state").length(2);
            table.string("kind").length(20);
            table.boolean("active").default(true);
            table.timestamps();

            table.unique(["firm_id", "number", "state"]);
            table.index(["firm_id", "user_id"]);
        })
        .await
}
