use laravel::db::AnyTransaction;

/// Court portal credentials (#28, ADR 0014). Login, password and notes are encrypted with APP_KEY.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("court_credentials", |table| {
            table.id();
            table.foreign_id("firm_id").constrained().cascade_on_delete();
            table.foreign_id("legal_case_id").nullable().constrained().cascade_on_delete();
            table.string("court_ref").length(40).nullable();
            table.string("portal_name");
            table.text("login");
            table.text("password");
            table.text("notes").nullable();
            table.foreign_id("created_by_id").nullable();
            table.foreign(["created_by_id"]).references("users", ["id"]).null_on_delete();
            table.timestamps();

            table.index(["firm_id", "legal_case_id"]);
        })
        .await
}
