use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("activity_log", |table| {
            table.id();
            table.foreign_id("firm_id").nullable().constrained().null_on_delete();
            table.foreign_id("user_id").nullable().constrained().null_on_delete();
            table.string("action");
            table.string("subject_type").nullable();
            table.big_integer("subject_id").nullable();
            table.json("metadata").default("{}");
            table.timestamp("created_at");

            table.index(["firm_id", "created_at"]);
            table.index(["action"]);
        })
        .await
}
