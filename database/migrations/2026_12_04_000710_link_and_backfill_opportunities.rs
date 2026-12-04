use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query(
        "ALTER TABLE contact_interactions ADD COLUMN opportunity_id BIGINT,
         ADD FOREIGN KEY (firm_id, contact_id, opportunity_id)
         REFERENCES opportunities(firm_id, contact_id, id)",
    )
    .statement()
    .await?;
    tx.query(
        "CREATE INDEX contact_interactions_opportunity
         ON contact_interactions (firm_id, contact_id, opportunity_id) WHERE opportunity_id IS NOT NULL",
    )
    .statement()
    .await?;
    // Intake titles never use the encrypted subject or description. The framework stores naive timestamps
    // in UTC, and a contact without a creation date takes the backfill time.
    tx.query(
        "INSERT INTO opportunities (firm_id, contact_id, stage_id, title, created_at, updated_at)
         SELECT contact.firm_id, contact.id, first_stage.id, 'Atendimento inicial',
                COALESCE(contact.created_at AT TIME ZONE 'UTC', now()), now()
         FROM contacts AS contact
         CROSS JOIN LATERAL (
             SELECT id FROM funnel_stages
             WHERE firm_id = contact.firm_id AND kind = 'open'
             ORDER BY position LIMIT 1
         ) AS first_stage
         WHERE contact.contact_type = 'lead' AND NOT EXISTS (
             SELECT 1 FROM opportunities
             WHERE firm_id = contact.firm_id AND contact_id = contact.id
         )",
    )
    .statement()
    .await?;
    Ok(())
}
