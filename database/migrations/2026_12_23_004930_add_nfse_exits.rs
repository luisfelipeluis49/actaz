//! Ways out of an unfinished NFS-e attempt, and the evidence each one needs (#459, ADR 0086).
//! Additive: documents that exist keep their state. `NULL` and `FALSE` mean "not known", never "safe".

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "ALTER TABLE nfse_documents
            ADD COLUMN last_request_at TIMESTAMPTZ NULL,
            ADD COLUMN nothing_sent BOOLEAN NOT NULL DEFAULT FALSE,
            ADD COLUMN not_found_confirmed_at TIMESTAMPTZ NULL",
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
                'validada_teste', 'encerrada_conflito', 'descartada', 'encerrada_sem_nota'
            ))",
    )
    .statement()
    .await?;
    Ok(())
}
