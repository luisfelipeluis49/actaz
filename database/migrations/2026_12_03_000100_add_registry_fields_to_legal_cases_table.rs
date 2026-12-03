use laravel::db::AnyTransaction;

/// Case registry fields (#23). Every new column is nullable or has a default so existing rows,
/// factories and parallel branches keep working.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("legal_cases", |table| {
            table.string("case_type").default("judicial");
            table.string("court_unit").nullable();
            table.string("district").nullable();
            table.string("state").length(2).nullable();
            table.string("instance").nullable();
            table.string("phase").nullable();
            table.string("subject").nullable();
            table.string("opposing_party").nullable();
            table.big_integer("cause_value_cents").nullable();
            table.date("opened_on").nullable();
            table.date("closed_on").nullable();
            table.text("description").nullable();

            table.index(["firm_id", "case_number"]);
            table.index(["firm_id", "responsible_user_id"]);
        })
        .await?;

    // The pre-registry placeholder status "open" maps to the registry's "active"...
    tx.query("UPDATE legal_cases SET status = 'active' WHERE status = 'open'")
        .statement()
        .await?;

    Ok(())
}
