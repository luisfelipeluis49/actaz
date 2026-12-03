use laravel::db::AnyTransaction;

/// Stagnation rules and alerts (#31). See `docs/domain/stagnation-alerts.md`.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("stagnation_rules", |table| {
            table.id();
            table.foreign_id("firm_id").constrained().cascade_on_delete();
            // NULL is the firm default; otherwise a slug from `support::practice_areas`.
            table.string("practice_area").length(100).nullable();
            table.integer("days");
            table.timestamps();

            table.unique(["firm_id", "practice_area"]);
        })
        .await?;

    // NULLs are distinct in a unique index, so the single firm default needs its own partial index...
    tx.query("CREATE UNIQUE INDEX stagnation_rules_firm_default_unique ON stagnation_rules (firm_id) WHERE practice_area IS NULL")
        .statement()
        .await?;

    tx.schema()
        .create("stagnation_alerts", |table| {
            table.id();
            table.foreign_id("firm_id").constrained().cascade_on_delete();
            table.foreign_id("legal_case_id").constrained().cascade_on_delete();
            table.foreign_id("responsible_user_id").nullable();
            table.foreign(["responsible_user_id"]).references("users", ["id"]).null_on_delete();
            table.date("last_movement_on");
            table.integer("days_without_movement");
            table.integer("threshold_days");
            table.string("status").length(20).default("open");
            table.foreign_id("dismissed_by_id").nullable();
            table.foreign(["dismissed_by_id"]).references("users", ["id"]).null_on_delete();
            table.text("dismissed_reason").nullable();
            table.date("dismissed_until").nullable();
            table.timestamp("dismissed_at").nullable();
            table.timestamp("resolved_at").nullable();
            table.timestamps();

            table.index(["firm_id", "status"]);
            table.index(["firm_id", "responsible_user_id", "status"]);
            table.index(["legal_case_id", "status"]);
        })
        .await?;

    // At most one open alert per case: the daily job is idempotent even if two runs overlap...
    tx.query("CREATE UNIQUE INDEX stagnation_alerts_one_open_per_case ON stagnation_alerts (legal_case_id) WHERE status = 'open'")
        .statement()
        .await?;

    Ok(())
}
