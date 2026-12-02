use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("profiles", |table| {
            table.id();
            table.string("name").unique();
            table.string("label_pt");
            table.string("description");
            table.timestamps();
        })
        .await?;

    tx.schema()
        .create("permissions", |table| {
            table.id();
            table.string("key").unique();
            table.string("area");
            table.string("description");
            table.timestamps();
        })
        .await?;

    tx.schema()
        .create("profile_permission", |table| {
            table.id();
            table.foreign_id("profile_id").constrained().cascade_on_delete();
            table.foreign_id("permission_id").constrained().cascade_on_delete();
            table.unique(["profile_id", "permission_id"]);
        })
        .await?;

    tx.schema()
        .create("firm_user", |table| {
            table.id();
            table.foreign_id("firm_id").constrained().cascade_on_delete();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.foreign_id("profile_id").constrained().restrict_on_delete();
            table.boolean("active").default(true);
            table.timestamps();
            table.unique(["firm_id", "user_id"]);
        })
        .await
}
