use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("appointments", |table| {
            table.id();
            table.foreign_id("firm_id").constrained().cascade_on_delete();
            table.foreign_id("legal_case_id").nullable().constrained().null_on_delete();
            table.foreign_id("responsible_user_id").nullable();
            table.foreign(["responsible_user_id"]).references("users", ["id"]).null_on_delete();
            table.foreign_id("created_by_id").nullable();
            table.foreign(["created_by_id"]).references("users", ["id"]).null_on_delete();
            table.string("area");
            table.string("title");
            table.timestamp("starts_at");
            table.timestamp("ends_at");
            table.boolean("all_day").default(false);
            table.string("location").length(500).nullable();
            table.text("notes").nullable();
            table.timestamps();

            table.index(["firm_id", "starts_at"]);
            table.index(["firm_id", "area"]);
        })
        .await
}
