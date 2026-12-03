use laravel::db::AnyTransaction;

/// Per-court holiday and suspension calendar (#25, ADR 0012).
///
/// `courts`, `court_units`, `court_calendar_years` and the `calendar_entries` rows with `firm_id IS NULL` are global
/// reference data (a documented exception to AGENTS.md rule 1). `calendar_entries` rows with a `firm_id` and every
/// `deadline_reviews` row are tenant-owned.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("courts", |table| {
            table.id();
            table.integer("segment");
            table.integer("tribunal_code");
            table.string("acronym").length(20);
            table.string("name");
            table.string("state").length(2).nullable();
            table.timestamps();

            table.unique(["segment", "tribunal_code"]);
        })
        .await?;

    tx.schema()
        .create("court_units", |table| {
            table.id();
            table.foreign_id("court_id").constrained().cascade_on_delete();
            table.foreign_id("parent_id").nullable();
            table.foreign(["parent_id"]).references("court_units", ["id"]).null_on_delete();
            table.string("kind").length(30);
            table.string("name");
            table.string("external_code").length(40).nullable();
            table.boolean("active").default(true);
            table.timestamps();

            table.index(["court_id", "external_code"]);
        })
        .await?;

    tx.schema()
        .create("court_calendar_years", |table| {
            table.id();
            table.foreign_id("court_id").constrained().cascade_on_delete();
            table.integer("year");
            table.string("legal_basis").length(500);
            table.timestamps();

            table.unique(["court_id", "year"]);
        })
        .await?;

    tx.schema()
        .create("calendar_entries", |table| {
            table.id();
            table.string("entry_key").length(36);
            table.integer("revision");
            table.boolean("is_current").default(true);
            table.foreign_id("firm_id").nullable().constrained().cascade_on_delete();
            table.string("scope").length(20);
            table.integer("segment").nullable();
            table.foreign_id("court_id").nullable().constrained().null_on_delete();
            table.foreign_id("court_unit_id").nullable().constrained().null_on_delete();
            table.string("applies_to").length(20);
            table.string("entry_type").length(30);
            table.date("starts_on");
            table.date("ends_on");
            table.timestamp("starts_at").nullable();
            table.timestamp("ends_at").nullable();
            table.string("title").length(500);
            table.string("legal_basis").length(500);
            table.string("source_url").length(1000).nullable();
            table.string("status").length(20);
            table.text("change_reason").nullable();
            table.foreign_id("created_by_id").nullable();
            table.foreign(["created_by_id"]).references("users", ["id"]).null_on_delete();
            table.string("import_source").length(40).nullable();
            table.text("import_external_id").nullable();
            table.timestamps();

            table.unique(["entry_key", "revision"]);
            table.index(["is_current", "status", "starts_on", "ends_on"]);
            table.index(["court_id", "starts_on", "ends_on"]);
            table.index(["firm_id", "is_current"]);
            table.index(["import_source", "import_external_id"]);
        })
        .await?;

    tx.schema()
        .create("deadline_reviews", |table| {
            table.id();
            table.foreign_id("firm_id").constrained().cascade_on_delete();
            table.foreign_id("deadline_id").constrained().cascade_on_delete();
            table.foreign_id("calendar_entry_id").nullable().constrained().null_on_delete();
            table.string("status").length(20).default("pending");
            table.date("previous_fatal_deadline");
            table.date("proposed_fatal_deadline");
            table.date("previous_soft_deadline");
            table.date("proposed_soft_deadline");
            table.date("proposed_publication_date").nullable();
            table.string("reason").length(1000);
            table.jsonb("proposed_calculation");
            table.foreign_id("resolved_by_id").nullable();
            table.foreign(["resolved_by_id"]).references("users", ["id"]).null_on_delete();
            table.timestamp("resolved_at").nullable();
            table.timestamps();

            table.index(["firm_id", "status"]);
            table.index(["deadline_id", "status"]);
        })
        .await
}
