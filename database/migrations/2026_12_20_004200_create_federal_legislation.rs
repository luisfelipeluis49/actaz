use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    create_federal_norms_table(tx).await?;
    create_federal_norm_articles_table(tx).await?;
    create_federal_norm_revisions_table(tx).await?;
    Ok(())
}

async fn create_federal_norms_table(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE TABLE federal_norms (
            id BIGSERIAL PRIMARY KEY,
            urn VARCHAR(200) NOT NULL UNIQUE,
            norm_type VARCHAR(48) NOT NULL CHECK (norm_type IN (
                'constituicao',
                'lei_complementar',
                'lei_ordinaria',
                'decreto_lei',
                'decreto',
                'medida_provisoria',
                'emenda_constitucional'
            )),
            code VARCHAR(64) NOT NULL,
            number VARCHAR(48) NOT NULL,
            year INTEGER NOT NULL CHECK (year BETWEEN 1824 AND 2100),
            title VARCHAR(320) NOT NULL,
            ementa TEXT NOT NULL,
            source_url TEXT NOT NULL CHECK (source_url LIKE 'https://%'),
            content_sha256 VARCHAR(64) NOT NULL CHECK (length(content_sha256) = 64),
            validity_status VARCHAR(24) NOT NULL CHECK (validity_status IN (
                'vigente',
                'parcialmente_revogada',
                'revogada',
                'nao_verificada'
            )),
            validity_checked_at TIMESTAMPTZ,
            fetched_at TIMESTAMPTZ NOT NULL,
            search_vector TSVECTOR GENERATED ALWAYS AS (
                setweight(to_tsvector('portuguese', coalesce(code, '')), 'A') ||
                setweight(to_tsvector('portuguese', coalesce(title, '')), 'B') ||
                setweight(to_tsvector('portuguese', coalesce(ementa, '')), 'C')
            ) STORED,
            created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
            CONSTRAINT federal_norms_vigente_checked
                CHECK (validity_status <> 'vigente' OR validity_checked_at IS NOT NULL),
            CONSTRAINT federal_norms_non_empty CHECK (
                btrim(urn) <> '' AND
                btrim(code) <> '' AND
                btrim(title) <> '' AND
                btrim(ementa) <> ''
            )
        )",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE INDEX federal_norms_search_vector_idx
         ON federal_norms USING GIN (search_vector)",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE INDEX federal_norms_type_year_idx
         ON federal_norms (norm_type, year)",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE INDEX federal_norms_lower_code_idx
         ON federal_norms (lower(code))",
    )
    .statement()
    .await?;

    Ok(())
}

async fn create_federal_norm_articles_table(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE TABLE federal_norm_articles (
            id BIGSERIAL PRIMARY KEY,
            federal_norm_id BIGINT NOT NULL REFERENCES federal_norms(id) ON DELETE CASCADE,
            article_key VARCHAR(48) NOT NULL,
            article_label VARCHAR(80) NOT NULL,
            caput TEXT NOT NULL,
            paragraphs_json JSONB NOT NULL DEFAULT '[]'::jsonb,
            incisos_json JSONB NOT NULL DEFAULT '[]'::jsonb,
            full_text TEXT NOT NULL,
            revoked BOOLEAN NOT NULL DEFAULT FALSE,
            revoked_by VARCHAR(200),
            redacao_dada_por VARCHAR(200),
            source_url TEXT NOT NULL CHECK (source_url LIKE 'https://%'),
            content_sha256 VARCHAR(64) NOT NULL CHECK (length(content_sha256) = 64),
            fetched_at TIMESTAMPTZ NOT NULL,
            search_vector TSVECTOR GENERATED ALWAYS AS (
                setweight(to_tsvector('portuguese', coalesce(article_label, '')), 'A') ||
                setweight(to_tsvector('portuguese', coalesce(full_text, '')), 'B')
            ) STORED,
            created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
            CONSTRAINT federal_norm_articles_unique_key UNIQUE (federal_norm_id, article_key)
        )",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE INDEX federal_norm_articles_search_vector_idx
         ON federal_norm_articles USING GIN (search_vector)",
    )
    .statement()
    .await?;

    Ok(())
}

async fn create_federal_norm_revisions_table(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE TABLE federal_norm_revisions (
            id BIGSERIAL PRIMARY KEY,
            federal_norm_id BIGINT NOT NULL REFERENCES federal_norms(id) ON DELETE CASCADE,
            article_key VARCHAR(48),
            change_kind VARCHAR(32) NOT NULL CHECK (change_kind IN (
                'norm_updated',
                'article_added',
                'article_amended',
                'article_revoked'
            )),
            previous_sha256 VARCHAR(64),
            new_sha256 VARCHAR(64) NOT NULL CHECK (length(new_sha256) = 64),
            redacao_dada_por VARCHAR(200),
            revoked_by VARCHAR(200),
            source_url TEXT NOT NULL CHECK (source_url LIKE 'https://%'),
            detected_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
        )",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE INDEX federal_norm_revisions_norm_detected_idx
         ON federal_norm_revisions (federal_norm_id, detected_at DESC)",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE OR REPLACE FUNCTION prevent_federal_norm_revision_update()
         RETURNS TRIGGER AS $$
         BEGIN
             RAISE EXCEPTION 'federal_norm_revisions is immutable; updates are not allowed';
         END;
         $$ LANGUAGE plpgsql",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE TRIGGER federal_norm_revisions_immutable_update
         BEFORE UPDATE ON federal_norm_revisions
         FOR EACH ROW
         EXECUTE FUNCTION prevent_federal_norm_revision_update()",
    )
    .statement()
    .await?;

    Ok(())
}
