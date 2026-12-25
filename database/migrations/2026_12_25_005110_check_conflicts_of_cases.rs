use laravel::db::Transaction;

/// The conflict check of a registered case (#519, ADR 0025). A clearance now belongs to an opportunity or to a case.
///
/// `conflict_status` stays `NULL` for the cases that exist: nobody checked them, and that is not "no conflict".
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    for sql in [
        "ALTER TABLE legal_cases ADD COLUMN conflict_status TEXT
            CHECK (conflict_status IN ('clear', 'partial', 'possible', 'incomplete', 'released'))",
        "ALTER TABLE conflict_clearances
            ALTER COLUMN opportunity_id DROP NOT NULL,
            ADD COLUMN legal_case_id BIGINT,
            ADD FOREIGN KEY (firm_id, legal_case_id) REFERENCES legal_cases(firm_id, id),
            ADD CONSTRAINT conflict_clearances_one_subject CHECK (num_nonnulls(opportunity_id, legal_case_id) = 1)",
        "CREATE INDEX conflict_clearances_case ON conflict_clearances (firm_id, legal_case_id)
            WHERE legal_case_id IS NOT NULL",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}
