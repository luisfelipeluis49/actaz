use laravel::db::Transaction;

/// The history of a deadline's dates (#519, ADR 0097): who changed them, why, and what stood before.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    // Why the date of a deadline was set by hand; NULL while the date is the one the engine counted.
    tx.query(
        "ALTER TABLE deadlines
            ADD COLUMN hand_basis TEXT NULL CHECK (hand_basis IN
                ('judge_extension','just_cause','suspension','judge_fixed','agreed_calendar','other'))",
    )
    .statement()
    .await?;

    tx.schema()
        .create("deadline_changes", |table| {
            table.id();
            table.foreign_id("firm_id").constrained().cascade_on_delete();
            table.foreign_id("deadline_id").constrained().cascade_on_delete();
            table.string("kind").length(40);
            // NULL for a change the system made (a portal intimation of the same act).
            table.foreign_id("changed_by_id").nullable();
            table.foreign(["changed_by_id"]).references("users", ["id"]).null_on_delete();
            // Free text may describe a sealed case, so it is always `Encrypted` ciphertext.
            table.text("reason_encrypted").nullable();
            table.date("previous_fatal_deadline");
            table.date("previous_soft_deadline");
            table.date("fatal_deadline");
            table.date("soft_deadline");
            // The facts the previous dates were counted from, with their calculation trail.
            table.json("previous");
            table.timestamps();

            table.index(["firm_id", "deadline_id"]);
        })
        .await
}
