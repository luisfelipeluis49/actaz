use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    for sql in [
        "CREATE TABLE firm_site_themes (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL UNIQUE REFERENCES firms(id) ON DELETE CASCADE,
            palette_key VARCHAR(64) NOT NULL DEFAULT 'default',
            primary_color VARCHAR(7) NOT NULL DEFAULT '#1e2e45',
            primary_deep_color VARCHAR(7) NOT NULL DEFAULT '#172435',
            accent_color VARCHAR(7) NOT NULL DEFAULT '#9a9162',
            accent_on_primary_color VARCHAR(7) NOT NULL DEFAULT '#9e9566',
            surface_color VARCHAR(7) NOT NULL DEFAULT '#e8e9e1',
            text_color VARCHAR(7) NOT NULL DEFAULT '#3a3a38',
            text_strong_color VARCHAR(7) NOT NULL DEFAULT '#1a1a1a',
            field_color VARCHAR(7) NOT NULL DEFAULT '#022a3a',
            muted_color VARCHAR(7) NOT NULL DEFAULT '#777777',
            font_pair_key VARCHAR(64) NOT NULL DEFAULT 'dm_serif_dm_sans',
            logo_path VARCHAR(255),
            logo_mime_type VARCHAR(64),
            logo_width INTEGER,
            logo_height INTEGER,
            favicon_path VARCHAR(255),
            favicon_mime_type VARCHAR(64),
            revision BIGINT NOT NULL DEFAULT 0,
            updated_by BIGINT REFERENCES users(id) ON DELETE SET NULL,
            updated_on VARCHAR(32),
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
        )",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}
