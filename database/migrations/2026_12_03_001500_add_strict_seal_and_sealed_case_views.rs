use laravel::db::AnyTransaction;

/// Strict secrecy and the view log of sealed cases (#99, ADR 0017). `docs/domain/sealed-cases.md`.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    // Sigilo estrito: the partner exception of ADR 0014 no longer applies; only the allow-list sees the case.
    // Defaults to false so existing rows, factories and parallel branches keep working.
    tx.schema()
        .alter("legal_cases", |table| {
            table.boolean("strict_seal").default(false);
        })
        .await?;
    // Only a sealed case can be strict, even if some code path forgets to clear the flag.
    tx.query("ALTER TABLE legal_cases ADD CONSTRAINT legal_cases_strict_seal_needs_seal CHECK (NOT strict_seal OR is_sealed)")
        .statement()
        .await?;

    // Append-only log of who opened a sealed case's own pages. Ids and a surface name only, never case text.
    // The foreign keys have no ON DELETE action: a row is never rewritten or removed by a cascade.
    // TODO(legal): retention of the view log (#81 B8/D5 suggests 3–5 years); until then rows are kept.
    tx.schema()
        .create("sealed_case_views", |table| {
            table.id();
            table.foreign_id("firm_id").constrained();
            table.foreign_id("legal_case_id").constrained();
            table.foreign_id("user_id").constrained();
            table.string("surface").length(40);
            table.timestamp("viewed_at");

            table.index(["legal_case_id", "viewed_at"]);
            table.index(["firm_id", "user_id"]);
        })
        .await?;

    tx.query(
        "CREATE FUNCTION sealed_case_views_append_only() RETURNS trigger LANGUAGE plpgsql AS $$ \
         BEGIN RAISE EXCEPTION 'sealed_case_views is append-only'; END $$",
    )
    .statement()
    .await?;
    tx.query(
        "CREATE TRIGGER sealed_case_views_no_update_or_delete BEFORE UPDATE OR DELETE ON sealed_case_views \
         FOR EACH ROW EXECUTE FUNCTION sealed_case_views_append_only()",
    )
    .statement()
    .await?;

    Ok(())
}
