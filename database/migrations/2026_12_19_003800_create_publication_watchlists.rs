use laravel::db::Transaction;

/// Creates `publication_watchlists` and `publication_watchlist_hits` for DJEN party-name and
/// custom-term monitoring with LGPD purpose limitation and homonym-review staging (#217).
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    create_publication_watchlists(tx).await?;
    create_publication_watchlist_hits(tx).await?;
    Ok(())
}

async fn create_publication_watchlists(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE TABLE publication_watchlists (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE CASCADE,
            kind VARCHAR(32) NOT NULL,
            contact_id BIGINT NULL REFERENCES contacts(id) ON DELETE CASCADE,
            term VARCHAR(200) NOT NULL,
            purpose_note VARCHAR(500) NULL,
            active BOOLEAN NOT NULL DEFAULT TRUE,
            created_by_user_id BIGINT NULL REFERENCES users(id) ON DELETE SET NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
            CONSTRAINT publication_watchlists_kind_check
                CHECK (kind IN ('contact', 'custom_term')),
            CONSTRAINT publication_watchlists_term_length_check
                CHECK (char_length(trim(term)) >= 5),
            CONSTRAINT publication_watchlists_lgpd_purpose_check
                CHECK (
                    (kind = 'contact' AND contact_id IS NOT NULL)
                    OR (
                        kind = 'custom_term'
                        AND contact_id IS NULL
                        AND purpose_note IS NOT NULL
                        AND char_length(trim(purpose_note)) >= 5
                    )
                )
        )",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE UNIQUE INDEX publication_watchlists_firm_contact_uidx
         ON publication_watchlists (firm_id, contact_id)
         WHERE contact_id IS NOT NULL",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE UNIQUE INDEX publication_watchlists_firm_custom_term_uidx
         ON publication_watchlists (firm_id, lower(term))
         WHERE kind = 'custom_term'",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE INDEX publication_watchlists_firm_active_idx
         ON publication_watchlists (firm_id, active)",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE INDEX publication_watchlists_firm_contact_idx
         ON publication_watchlists (firm_id, contact_id)",
    )
    .statement()
    .await?;

    Ok(())
}

async fn create_publication_watchlist_hits(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE TABLE publication_watchlist_hits (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE CASCADE,
            watchlist_id BIGINT NOT NULL REFERENCES publication_watchlists(id) ON DELETE CASCADE,
            contact_id BIGINT NULL REFERENCES contacts(id) ON DELETE SET NULL,
            legal_case_id BIGINT NULL REFERENCES legal_cases(id) ON DELETE SET NULL,
            source VARCHAR(32) NOT NULL,
            source_id VARCHAR(128) NOT NULL,
            tribunal VARCHAR(32) NULL,
            case_number VARCHAR(64) NULL,
            availability_date DATE NOT NULL,
            matched_term VARCHAR(200) NOT NULL,
            excerpt TEXT NOT NULL,
            source_url TEXT NULL,
            status VARCHAR(32) NOT NULL DEFAULT 'pending_review',
            homonym_warning BOOLEAN NOT NULL DEFAULT TRUE,
            homonym_confirmed BOOLEAN NOT NULL DEFAULT FALSE,
            reviewed_by_user_id BIGINT NULL REFERENCES users(id) ON DELETE SET NULL,
            reviewed_at TIMESTAMPTZ NULL,
            expires_at TIMESTAMPTZ NOT NULL,
            revision BIGINT NOT NULL DEFAULT 1,
            created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
            UNIQUE (firm_id, watchlist_id, source, source_id),
            CONSTRAINT publication_watchlist_hits_status_check
                CHECK (status IN ('pending_review', 'linked', 'dismissed', 'expired'))
        )",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE INDEX publication_watchlist_hits_firm_status_idx
         ON publication_watchlist_hits (firm_id, status)",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE INDEX publication_watchlist_hits_firm_expires_idx
         ON publication_watchlist_hits (firm_id, expires_at)",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE INDEX publication_watchlist_hits_firm_contact_idx
         ON publication_watchlist_hits (firm_id, contact_id)",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE INDEX publication_watchlist_hits_firm_case_idx
         ON publication_watchlist_hits (firm_id, legal_case_id)",
    )
    .statement()
    .await?;

    Ok(())
}
