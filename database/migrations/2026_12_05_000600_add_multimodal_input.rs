use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    for sql in [
        "ALTER TABLE vault_documents DROP CONSTRAINT vault_documents_mime_type_check",
        "ALTER TABLE vault_documents ADD CONSTRAINT vault_documents_mime_type_check CHECK (
            mime_type IN (
                'application/pdf',
                'text/plain',
                'image/jpeg',
                'image/png',
                'image/webp',
                'image/heic',
                'image/heif',
                'audio/mpeg',
                'audio/mp3',
                'audio/wav',
                'audio/m4a',
                'audio/ogg',
                'audio/webm',
                'video/mp4',
                'video/webm'
            )
        )",
        "ALTER TABLE vault_documents
            ADD COLUMN transcript_encrypted TEXT,
            ADD COLUMN transcript_model VARCHAR(100),
            ADD COLUMN transcribed_at TIMESTAMPTZ",
        "CREATE TABLE agent_run_attachments (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE RESTRICT,
            session_id BIGINT NOT NULL,
            run_id BIGINT NOT NULL,
            vault_document_id BIGINT NOT NULL,
            mime_type TEXT NOT NULL,
            size_bytes BIGINT NOT NULL CHECK (size_bytes BETWEEN 1 AND 10485760),
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            FOREIGN KEY (firm_id, session_id) REFERENCES agent_sessions(firm_id, id) ON DELETE CASCADE,
            FOREIGN KEY (firm_id, run_id) REFERENCES agent_runs(firm_id, id) ON DELETE CASCADE,
            FOREIGN KEY (firm_id, vault_document_id) REFERENCES vault_documents(firm_id, id) ON DELETE RESTRICT
        )",
        "CREATE INDEX agent_run_attachments_run ON agent_run_attachments (firm_id, run_id, id ASC)",
        "ALTER TABLE agent_messages ADD COLUMN attachments_json TEXT",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}
