use laravel::db::AnyTransaction;

/// DJEN tribunals and the date each last sent a batch (`GET /api/v1/comunicacao/tribunal`, #90, ADR 0016).
///
/// Global reference data, like #25's `courts` (a documented exception to AGENTS.md rule 1): it holds only public
/// facts about tribunals, no firm data, and firms only read it.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("djen_tribunals", |table| {
            table.id();
            table.string("acronym").length(20);
            table.string("name").length(255);
            table.string("state").length(2).nullable();
            table.date("last_sent_on").nullable();
            table.timestamp("checked_at");
            table.timestamps();

            table.unique(["acronym"]);
        })
        .await
}
