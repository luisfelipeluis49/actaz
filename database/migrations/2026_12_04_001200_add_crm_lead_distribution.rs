use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    for sql in [
        "ALTER TABLE firms ADD COLUMN crm_auto_distribution_enabled BOOLEAN NOT NULL DEFAULT FALSE",
        "ALTER TABLE firm_user ADD COLUMN last_assigned_at TIMESTAMPTZ",
        "CREATE TABLE firm_user_practice_areas (
            firm_id BIGINT NOT NULL REFERENCES firms(id),
            firm_user_id BIGINT NOT NULL,
            practice_area VARCHAR(16) NOT NULL CHECK (practice_area IN
                ('civel', 'trabalhista', 'previdenciario', 'criminal', 'familia', 'tributario',
                 'empresarial', 'consumidor', 'outro')),
            PRIMARY KEY (firm_user_id, practice_area),
            FOREIGN KEY (firm_id, firm_user_id) REFERENCES firm_user(firm_id, id) ON DELETE CASCADE
        )",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}
