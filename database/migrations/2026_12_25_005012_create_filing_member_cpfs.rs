//! The CPF an administrator recorded for a member. A certificate is stored only for this CPF (#457, ADR 0079).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE TABLE filing_member_cpfs (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE CASCADE,
            user_id BIGINT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            cpf TEXT NOT NULL,
            cpf_hint VARCHAR(2) NOT NULL,
            recorded_by_user_id BIGINT NULL REFERENCES users(id) ON DELETE SET NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
            UNIQUE (firm_id, user_id)
        )",
    )
    .statement()
    .await?;
    Ok(())
}
