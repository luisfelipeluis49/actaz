use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    for sql in [
        "CREATE EXTENSION IF NOT EXISTS vector",
        "CREATE TABLE firm_memories (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE RESTRICT,
            user_id BIGINT REFERENCES users(id) ON DELETE SET NULL,
            scope TEXT NOT NULL CHECK (scope IN ('firm','personal')),
            status TEXT NOT NULL CHECK (status IN ('approved','proposed','rejected')),
            title TEXT NOT NULL,
            content_encrypted TEXT NOT NULL,
            proposed_by_agent TEXT,
            approved_by_id BIGINT REFERENCES users(id) ON DELETE SET NULL,
            approved_at TIMESTAMPTZ,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            UNIQUE (firm_id, id)
        )",
        "CREATE INDEX firm_memories_firm_status ON firm_memories (firm_id, status, scope, id DESC)",
        "CREATE TABLE rag_chunks (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE RESTRICT,
            source_type TEXT NOT NULL CHECK (source_type IN ('vault_document','legal_case','publication','firm_memory')),
            source_id BIGINT NOT NULL,
            chunk_index INTEGER NOT NULL CHECK (chunk_index >= 0),
            legal_case_id BIGINT,
            embedding_model TEXT NOT NULL,
            embedding_dimensions INTEGER NOT NULL CHECK (embedding_dimensions BETWEEN 1 AND 2000),
            content_hash CHAR(64) NOT NULL CHECK (content_hash ~ '^[0-9a-f]{64}$'),
            content_encrypted TEXT NOT NULL,
            embedding vector(1536) NOT NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            UNIQUE (firm_id, source_type, source_id, chunk_index)
        )",
        "CREATE INDEX rag_chunks_firm_source ON rag_chunks (firm_id, source_type, source_id)",
        "CREATE INDEX rag_chunks_firm_case ON rag_chunks (firm_id, legal_case_id) WHERE legal_case_id IS NOT NULL",
        "CREATE INDEX rag_chunks_embedding_hnsw ON rag_chunks USING hnsw (embedding vector_cosine_ops)",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}
