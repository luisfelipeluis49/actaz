use laravel::db::AnyTransaction;

/// Hearings (audiências) of a case (#30). Times are stored in UTC and shown in America/Sao_Paulo.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("hearings", |table| {
            table.id();
            table.foreign_id("firm_id").constrained().cascade_on_delete();
            table.foreign_id("legal_case_id").constrained().cascade_on_delete();
            table.foreign_id("responsible_user_id").nullable();
            table.foreign(["responsible_user_id"]).references("users", ["id"]).null_on_delete();
            table.foreign_id("created_by_id").nullable();
            table.foreign(["created_by_id"]).references("users", ["id"]).null_on_delete();
            table.string("hearing_type");
            table.timestamp("starts_at");
            table.timestamp("ends_at").nullable();
            table.string("mode");
            table.string("location").length(500).nullable();
            table.string("link").length(500).nullable();
            table.string("status").default("scheduled");
            table.text("outcome_notes").nullable();
            table.timestamps();

            table.index(["firm_id", "starts_at"]);
            table.index(["firm_id", "legal_case_id"]);
        })
        .await
}
