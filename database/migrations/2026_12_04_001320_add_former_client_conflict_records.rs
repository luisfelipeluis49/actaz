use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    for statement in [
        "ALTER TABLE crm_conflict_records ALTER COLUMN purge_on DROP NOT NULL",
        "ALTER TABLE crm_conflict_records ADD COLUMN kind TEXT NOT NULL DEFAULT 'ex_lead'
            CHECK (kind IN ('ex_lead', 'ex_cliente'))",
        "ALTER TABLE crm_conflict_records ADD COLUMN engagement_start_year INTEGER",
        "ALTER TABLE crm_conflict_records ADD COLUMN engagement_end_year INTEGER",
        "ALTER TABLE crm_conflict_records ADD CONSTRAINT crm_conflict_records_purge_by_kind
            CHECK ((kind = 'ex_lead' AND purge_on IS NOT NULL) OR (kind = 'ex_cliente' AND purge_on IS NULL))",
        "ALTER TABLE crm_conflict_records ADD CONSTRAINT crm_conflict_records_engagement_years
            CHECK ((engagement_start_year IS NULL) = (engagement_end_year IS NULL)
                AND (engagement_start_year IS NULL OR engagement_end_year >= engagement_start_year))",
        "DROP INDEX crm_conflict_records_firm_purge",
        "CREATE INDEX crm_conflict_records_firm_purge ON crm_conflict_records (firm_id, kind, purge_on, id)",
    ] {
        tx.query(statement).statement().await?;
    }
    Ok(())
}
