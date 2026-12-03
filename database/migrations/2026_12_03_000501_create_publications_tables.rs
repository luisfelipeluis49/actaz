use laravel::db::AnyTransaction;

/// Publications captured per firm (#27, ADR 0013). Each firm keeps its own copy of a source item, keyed on
/// `(firm_id, source, source_id)`, so AGENTS.md rule 1 holds without a global table.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("publications", |table| {
            table.id();
            table.foreign_id("firm_id").constrained().cascade_on_delete();
            table.string("source").length(20);
            table.string("source_id").length(64);
            table.string("source_hash").nullable();
            table.text("source_url").nullable();
            table.string("tribunal").length(20);
            table.string("court_unit").length(500).nullable();
            table.string("court_unit_source_id").length(64).nullable();
            table.string("case_number").length(25).nullable();
            table.string("communication_type").nullable();
            table.string("document_type").nullable();
            table.string("procedural_class").nullable();
            table.string("medium").length(2).nullable();
            table.date("availability_date");
            table.date("publication_date").nullable();
            table.string("publication_rule_version").length(32).nullable();
            table.text("raw_text");
            table.jsonb("raw_payload");
            table.string("content_sha256").length(64);
            table.boolean("source_active").default(true);
            table.date("cancelled_on").nullable();
            table.text("cancellation_reason").nullable();
            table.foreign_id("legal_case_id").nullable().constrained().null_on_delete();
            table.string("match_reason").length(20).nullable();
            table.foreign_id("matched_by_user_id").nullable();
            table.foreign(["matched_by_user_id"]).references("users", ["id"]).null_on_delete();
            table.foreign_id("suggested_user_id").nullable();
            table.foreign(["suggested_user_id"]).references("users", ["id"]).null_on_delete();
            table.string("status").length(20);
            table.text("dismissed_reason").nullable();
            table.timestamp("seen_at").nullable();
            table.timestamp("first_seen_at");
            table.timestamp("last_seen_at");
            table.timestamps();

            table.unique(["firm_id", "source", "source_id"]);
            table.index(["firm_id", "status", "availability_date"]);
            table.index(["firm_id", "case_number"]);
            table.index(["firm_id", "legal_case_id"]);
        })
        .await?;

    tx.schema()
        .create("publication_revisions", |table| {
            table.id();
            table.foreign_id("firm_id").constrained().cascade_on_delete();
            table.foreign_id("publication_id").constrained().cascade_on_delete();
            table.jsonb("raw_payload");
            table.string("content_sha256").length(64);
            table.timestamps();

            table.index(["firm_id", "publication_id"]);
        })
        .await?;

    tx.schema()
        .create("publication_import_runs", |table| {
            table.id();
            table.foreign_id("firm_id").constrained().cascade_on_delete();
            table.string("source").length(20);
            table.string("query_kind").length(20);
            table.string("query_key").length(40);
            table.date("date_from");
            table.date("date_to");
            table.timestamp("started_at");
            table.timestamp("finished_at").nullable();
            table.integer("http_status").nullable();
            table.integer("requests").default(0);
            table.integer("items_seen").default(0);
            table.integer("items_kept").default(0);
            table.integer("items_new").default(0);
            table.integer("items_changed").default(0);
            table.integer("items_cancelled").default(0);
            table.string("error").length(255).nullable();
            table.timestamps();

            table.index(["firm_id", "started_at"]);
        })
        .await?;

    tx.schema()
        .create("publication_deadlines", |table| {
            table.id();
            table.foreign_id("firm_id").constrained().cascade_on_delete();
            table.foreign_id("publication_id").constrained().cascade_on_delete();
            table.foreign_id("deadline_id").constrained().cascade_on_delete();
            table.foreign_id("created_by_id").nullable();
            table.foreign(["created_by_id"]).references("users", ["id"]).null_on_delete();
            table.timestamps();

            table.unique(["publication_id", "deadline_id"]);
            table.index(["firm_id", "deadline_id"]);
        })
        .await
}
