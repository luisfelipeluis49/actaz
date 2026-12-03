use laravel::db::AnyTransaction;

/// Reviews of deadlines whose source publication was cancelled or changed at the source (#91, ADR 0016), and the
/// cancellation columns of `deadlines`. Every new `deadlines` column is nullable, so existing rows and factories keep
/// working; a deadline is open while `completed_at IS NULL AND cancelled_at IS NULL`.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("deadlines", |table| {
            table.timestamp("cancelled_at").nullable();
            table.foreign_id("cancelled_by_id").nullable();
            table.foreign(["cancelled_by_id"]).references("users", ["id"]).null_on_delete();
            table.text("cancellation_reason").nullable();
        })
        .await?;

    tx.schema()
        .create("publication_reviews", |table| {
            table.id();
            table.foreign_id("firm_id").constrained().cascade_on_delete();
            table.foreign_id("publication_id").constrained().cascade_on_delete();
            table.foreign_id("deadline_id").constrained().cascade_on_delete();
            table.string("kind").length(20);
            table.string("status").length(20).default("pending");
            table.string("previous_sha256").length(64);
            table.string("current_sha256").length(64);
            table.date("fatal_deadline_before");
            table.date("fatal_deadline_after").nullable();
            table.date("trigger_date_after").nullable();
            table.text("decision_reason").nullable();
            table.foreign_id("decided_by_id").nullable();
            table.foreign(["decided_by_id"]).references("users", ["id"]).null_on_delete();
            table.timestamp("decided_at").nullable();
            table.timestamps();

            table.index(["firm_id", "status"]);
            table.index(["deadline_id", "status"]);
        })
        .await?;

    // At most one pending review per deadline: a second change while pending updates that row...
    tx.query(
        "CREATE UNIQUE INDEX publication_reviews_one_pending_per_deadline \
         ON publication_reviews (deadline_id) WHERE status = 'pending'",
    )
    .statement()
    .await?;

    Ok(())
}
