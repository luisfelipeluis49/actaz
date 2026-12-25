use laravel::db::Transaction;

/// An answer that goes out before the decision on a deletion request (#519, ADR 0063 §5). It does not use the columns of
/// the final answer, which would then count as sent.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "ALTER TABLE data_subject_requests
         ADD COLUMN interim_response_encrypted TEXT,
         ADD COLUMN interim_response_sent_at TIMESTAMPTZ,
         ADD CONSTRAINT data_subject_requests_interim_check
             CHECK (interim_response_encrypted IS NULL OR interim_response_sent_at IS NOT NULL)",
    )
    .statement()
    .await?;
    Ok(())
}
