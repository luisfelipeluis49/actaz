use laravel::db::AnyTransaction;

/// Case outcome (#186, #71, ADR 0071). The outcome is recorded from the firm's client's side. It holds no free text and
/// no personal data, so it needs no encryption and erasure leaves it as an anonymous statistic. `revision` is the
/// stale-tab guard for the outcome form: it starts at 1 and every outcome write bumps it.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query(
        "ALTER TABLE legal_cases
         ADD COLUMN outcome VARCHAR(32) NULL,
         ADD COLUMN outcome_at DATE NULL,
         ADD COLUMN outcome_amount_cents BIGINT NULL,
         ADD COLUMN revision BIGINT NOT NULL DEFAULT 1,
         ADD CONSTRAINT legal_cases_outcome_check CHECK (outcome IS NULL OR outcome IN (
             'procedente', 'parcialmente_procedente', 'improcedente', 'acordo',
             'desistencia', 'extinto_sem_merito', 'outro'
         )),
         ADD CONSTRAINT legal_cases_outcome_complete_check CHECK (
             (outcome IS NULL AND outcome_at IS NULL AND outcome_amount_cents IS NULL)
             OR (outcome IS NOT NULL AND outcome_at IS NOT NULL)
         ),
         ADD CONSTRAINT legal_cases_outcome_amount_check CHECK (outcome_amount_cents IS NULL OR outcome_amount_cents >= 0)",
    )
    .statement()
    .await?;
    tx.query(
        "CREATE INDEX legal_cases_outcome_idx ON legal_cases (firm_id, outcome_at) WHERE outcome IS NOT NULL",
    )
    .statement()
    .await?;
    Ok(())
}
