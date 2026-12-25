use laravel::db::Transaction;

/// A publication that goes to another case leaves its deadlines behind (#519). `moved_at` stays on the link until a
/// person says the deadline belongs to its case, or the publication comes back. Links that already point at another
/// case are marked by this migration.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "ALTER TABLE publication_deadlines
            ADD COLUMN moved_at TIMESTAMPTZ NULL,
            ADD COLUMN move_checked_at TIMESTAMPTZ NULL,
            ADD COLUMN move_checked_by_id BIGINT NULL REFERENCES users(id) ON DELETE SET NULL",
    )
    .statement()
    .await?;
    tx.query(
        "CREATE INDEX publication_deadlines_moved_index ON publication_deadlines (firm_id, deadline_id)
         WHERE moved_at IS NOT NULL",
    )
    .statement()
    .await?;
    tx.query(
        "UPDATE publication_deadlines l SET moved_at = NOW()
         FROM publications p, deadlines d
         WHERE p.id = l.publication_id AND p.firm_id = l.firm_id
           AND d.id = l.deadline_id AND d.firm_id = l.firm_id
           AND p.legal_case_id <> d.legal_case_id AND d.cancelled_at IS NULL",
    )
    .statement()
    .await?;
    Ok(())
}
