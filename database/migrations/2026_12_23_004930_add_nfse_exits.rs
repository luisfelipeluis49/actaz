//! Ways out of an unfinished NFS-e attempt, and the evidence each one needs (#459, ADR 0086).
//! Additive: documents that exist keep their state. `NULL` and `FALSE` mean "not known", never "safe".
//!
//! `reopened_late` marks a closed attempt whose note came back afterwards. It can stand beside the attempt that
//! was started meanwhile, so the index leaves it out; it is never sent again, and while it is open nothing else
//! is sent for its invoice either.

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "ALTER TABLE nfse_documents
            ADD COLUMN last_request_at TIMESTAMPTZ NULL,
            ADD COLUMN nothing_sent BOOLEAN NOT NULL DEFAULT FALSE,
            ADD COLUMN not_found_confirmed_at TIMESTAMPTZ NULL,
            ADD COLUMN reopened_late BOOLEAN NOT NULL DEFAULT FALSE",
    )
    .statement()
    .await?;
    tx.query("ALTER TABLE nfse_documents DROP CONSTRAINT nfse_documents_status_check")
        .statement()
        .await?;
    tx.query(
        "ALTER TABLE nfse_documents ADD CONSTRAINT nfse_documents_status_check
            CHECK (status IN (
                'preparada', 'enviando', 'autorizada', 'rejeitada',
                'incerta', 'nao_localizada', 'cancelando', 'cancelada',
                'validada_teste', 'encerrada_conflito', 'descartada', 'encerrada_sem_nota',
                'encerrada_nota_manual'
            ))",
    )
    .statement()
    .await?;
    let late_notes_beside_the_active_one = [
        "DROP INDEX nfse_documents_one_active_per_invoice_env",
        "CREATE UNIQUE INDEX nfse_documents_one_active_per_invoice_env
            ON nfse_documents (firm_id, invoice_id, environment)
            WHERE status IN ('preparada', 'enviando', 'autorizada', 'incerta', 'nao_localizada', 'cancelando')
              AND NOT reopened_late",
    ];
    for statement in late_notes_beside_the_active_one {
        tx.query(statement).statement().await?;
    }
    Ok(())
}
