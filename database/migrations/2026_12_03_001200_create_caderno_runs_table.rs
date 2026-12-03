use laravel::db::AnyTransaction;

/// Audit rows of the DJEN caderno reconciliation (#89, ADR 0016): one per firm, tribunal and caderno date.
/// Counts only; no publication content, no URL.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("caderno_runs", |table| {
            table.id();
            table.foreign_id("firm_id").constrained().cascade_on_delete();
            table.string("tribunal").length(20);
            table.date("caderno_date");
            table.integer("caderno_version").nullable();
            table.string("status").length(20);
            table.big_integer("items_scanned").default(0);
            table.integer("items_matched").default(0);
            table.integer("matched_by_cnj").default(0);
            table.integer("matched_by_oab").default(0);
            table.integer("items_already_imported").default(0);
            table.integer("items_missed").default(0);
            table.big_integer("bytes").default(0);
            table.big_integer("duration_ms").default(0);
            table.boolean("hash_ok").nullable();
            table.string("error").length(255).nullable();
            table.timestamp("started_at");
            table.timestamp("finished_at").nullable();
            table.timestamps();

            table.index(["firm_id", "caderno_date"]);
        })
        .await
}
