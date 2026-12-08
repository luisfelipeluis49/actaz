use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query(
        "ALTER TABLE firm_user
            ADD COLUMN status VARCHAR(20) NOT NULL DEFAULT 'ativo'
                CHECK (status IN ('convidado', 'ativo', 'suspenso', 'removido')),
            ADD COLUMN invited_by_user_id BIGINT NULL REFERENCES users(id) ON DELETE SET NULL,
            ADD COLUMN invited_at TIMESTAMPTZ NULL,
            ADD COLUMN invite_expires_at TIMESTAMPTZ NULL,
            ADD COLUMN invite_token_hash VARCHAR(64) NULL,
            ADD COLUMN accepted_at TIMESTAMPTZ NULL,
            ADD COLUMN suspended_at TIMESTAMPTZ NULL,
            ADD COLUMN suspended_by_user_id BIGINT NULL REFERENCES users(id) ON DELETE SET NULL,
            ADD COLUMN suspension_reason TEXT NULL,
            ADD COLUMN last_accessed_at TIMESTAMPTZ NULL,
            ADD COLUMN revision BIGINT NOT NULL DEFAULT 1",
    )
    .statement()
    .await?;

    tx.query(
        "UPDATE firm_user
         SET status = CASE
             WHEN removed_at IS NOT NULL THEN 'removido'
             WHEN active = false THEN 'suspenso'
             ELSE 'ativo'
         END",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE UNIQUE INDEX firm_user_invite_token_hash_unique
         ON firm_user (invite_token_hash)
         WHERE invite_token_hash IS NOT NULL",
    )
    .statement()
    .await?;

    tx.query(
        "ALTER TABLE legal_cases
         ADD COLUMN secrecy_lifted_by_user_id BIGINT NULL REFERENCES users(id) ON DELETE SET NULL",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE TABLE sod_overrides (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE CASCADE,
            rule_key VARCHAR(64) NOT NULL,
            justification TEXT NOT NULL,
            relaxed_by_user_id BIGINT NOT NULL REFERENCES users(id) ON DELETE RESTRICT,
            relaxed_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            revoked_at TIMESTAMPTZ NULL,
            revoked_by_user_id BIGINT NULL REFERENCES users(id) ON DELETE RESTRICT
        )",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE UNIQUE INDEX sod_overrides_active_unique
         ON sod_overrides (firm_id, rule_key)
         WHERE revoked_at IS NULL",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE TABLE access_reviews (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE CASCADE,
            reviewed_by_user_id BIGINT NOT NULL REFERENCES users(id) ON DELETE RESTRICT,
            reviewed_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            member_count INTEGER NOT NULL,
            dormant_count INTEGER NOT NULL,
            over_privileged_count INTEGER NOT NULL,
            notes TEXT NULL
        )",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE FUNCTION reject_access_review_mutation() RETURNS trigger LANGUAGE plpgsql AS $$
        BEGIN
            RAISE EXCEPTION 'access_reviews is append-only';
        END;
        $$",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE TRIGGER access_reviews_append_only
         BEFORE UPDATE OR DELETE OR TRUNCATE ON access_reviews
         FOR EACH STATEMENT EXECUTE FUNCTION reject_access_review_mutation()",
    )
    .statement()
    .await?;

    Ok(())
}
