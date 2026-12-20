use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    create_legal_authorities_table(tx).await?;
    create_legal_authority_revisions_table(tx).await?;
    Ok(())
}

async fn create_legal_authorities_table(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE TABLE legal_authorities (
            id BIGSERIAL PRIMARY KEY,
            court VARCHAR(16) NOT NULL CHECK (court IN ('STF', 'STJ')),
            kind VARCHAR(32) NOT NULL
                CHECK (kind IN ('sumula', 'sumula_vinculante', 'tese', 'tema_repetitivo', 'repercussao_geral')),
            identifier VARCHAR(120) NOT NULL,
            title VARCHAR(300) NOT NULL,
            enunciado TEXT NOT NULL,
            source_url TEXT NOT NULL,
            edition VARCHAR(120) NOT NULL,
            published_on DATE NOT NULL,
            validity_status VARCHAR(24) NOT NULL
                CHECK (validity_status IN ('vigente', 'cancelada', 'superada', 'nao_verificada')),
            validity_checked_at TIMESTAMPTZ,
            retrieved_at TIMESTAMPTZ NOT NULL,
            text_sha256 VARCHAR(64) NOT NULL,
            search_vector TSVECTOR GENERATED ALWAYS AS (
                setweight(to_tsvector('portuguese', coalesce(identifier, '')), 'A') ||
                setweight(to_tsvector('portuguese', coalesce(title, '')), 'B') ||
                setweight(to_tsvector('portuguese', coalesce(enunciado, '')), 'C') ||
                setweight(to_tsvector('portuguese', coalesce(edition, '')), 'D')
            ) STORED,
            created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
            CONSTRAINT legal_authorities_unique_ref UNIQUE (court, kind, identifier),
            CONSTRAINT legal_authorities_vigente_checked
                CHECK (validity_status <> 'vigente' OR validity_checked_at IS NOT NULL),
            CONSTRAINT legal_authorities_non_empty_provenance CHECK (
                btrim(identifier) <> '' AND
                btrim(title) <> '' AND
                btrim(enunciado) <> '' AND
                btrim(source_url) <> '' AND
                source_url LIKE 'https://%' AND
                btrim(edition) <> '' AND
                length(text_sha256) = 64
            )
        )",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE INDEX legal_authorities_search_vector_idx
         ON legal_authorities USING GIN (search_vector)",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE INDEX legal_authorities_court_kind_status_idx
         ON legal_authorities (court, kind, validity_status)",
    )
    .statement()
    .await?;

    Ok(())
}

async fn create_legal_authority_revisions_table(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE TABLE legal_authority_revisions (
            id BIGSERIAL PRIMARY KEY,
            legal_authority_id BIGINT NOT NULL REFERENCES legal_authorities(id) ON DELETE CASCADE,
            previous_enunciado TEXT NOT NULL,
            new_enunciado TEXT NOT NULL,
            previous_sha256 VARCHAR(64) NOT NULL,
            new_sha256 VARCHAR(64) NOT NULL,
            previous_status VARCHAR(24) NOT NULL,
            new_status VARCHAR(24) NOT NULL,
            change_kind VARCHAR(32) NOT NULL CHECK (change_kind IN ('text_changed', 'status_changed', 'both')),
            source_url TEXT NOT NULL,
            detected_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
        )",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE INDEX legal_authority_revisions_authority_detected_idx
         ON legal_authority_revisions (legal_authority_id, detected_at DESC)",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE OR REPLACE FUNCTION prevent_legal_authority_revision_update()
         RETURNS TRIGGER AS $$
         BEGIN
             RAISE EXCEPTION 'legal_authority_revisions is immutable; updates are not allowed';
         END;
         $$ LANGUAGE plpgsql",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE TRIGGER legal_authority_revisions_immutable_update
         BEFORE UPDATE ON legal_authority_revisions
         FOR EACH ROW
         EXECUTE FUNCTION prevent_legal_authority_revision_update()",
    )
    .statement()
    .await?;

    Ok(())
}
