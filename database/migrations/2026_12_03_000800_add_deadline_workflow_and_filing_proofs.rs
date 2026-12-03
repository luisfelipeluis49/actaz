use laravel::db::AnyTransaction;

/// Deadline work workflow (#29, ADR 0015): triage → assigned → in_progress → filed → completed, with filing
/// proofs and a double-check by a second user. `workflow_status` is nullable so `DeadlineFactory` and other
/// branches keep working; a NULL is read as `assigned` / `triage` (see `models::deadline_workflow`).
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("deadlines", |table| {
            table.string("workflow_status").nullable();

            table.index(["firm_id", "workflow_status"]);
        })
        .await?;

    // Existing rows: completed ones stay completed; open ones are assigned when they have an assignee...
    tx.query(
        "UPDATE deadlines SET workflow_status = CASE \
            WHEN completed_at IS NOT NULL THEN 'completed' \
            WHEN assignee_id IS NOT NULL THEN 'assigned' \
            ELSE 'triage' END",
    )
    .statement()
    .await?;

    tx.schema()
        .create("filing_proofs", |table| {
            table.id();
            table.foreign_id("firm_id").constrained().cascade_on_delete();
            table.foreign_id("deadline_id").constrained().cascade_on_delete();
            table.foreign_id("uploaded_by_id").nullable();
            table.foreign(["uploaded_by_id"]).references("users", ["id"]).null_on_delete();
            // Plain for ordinary cases; `crypt::encrypt_string` ciphertext when `is_encrypted` (sealed case).
            table.text("protocol_number");
            table.timestamp("filed_at");
            table.string("disk");
            table.string("storage_path").length(500);
            table.big_integer("size");
            table.string("mime");
            // SHA-256 of the plaintext file, lowercase hex.
            table.string("sha256").length(64);
            table.boolean("is_encrypted").default(false);
            // Double-check outcome: `approved` or `returned`, with the reviewer and (for returns) the reason,
            // encrypted like `protocol_number` when `is_encrypted`.
            table.string("review_status").nullable();
            table.foreign_id("reviewed_by_id").nullable();
            table.foreign(["reviewed_by_id"]).references("users", ["id"]).null_on_delete();
            table.timestamp("reviewed_at").nullable();
            table.text("return_reason").nullable();
            table.timestamps();

            table.index(["firm_id", "deadline_id"]);
        })
        .await
}
