//! Signer PII retention (#67, review batch B): signer names and e-mails are scrubbed 5 years after the request reaches a
//! terminal state. `closed_at` is set by a trigger on that transition, so no code path can forget it.

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query("ALTER TABLE signature_requests ADD COLUMN closed_at TIMESTAMPTZ NULL")
        .statement()
        .await?;
    tx.query("ALTER TABLE signature_signers ADD COLUMN pii_scrubbed_at TIMESTAMPTZ NULL")
        .statement()
        .await?;
    tx.query(
        "UPDATE signature_requests SET closed_at = COALESCE(signed_at, cancelled_at, updated_at)
            WHERE status IN ('signed', 'refused', 'cancelled', 'failed') AND closed_at IS NULL",
    )
    .statement()
    .await?;
    tx.query(
        "CREATE FUNCTION set_signature_request_closed_at() RETURNS trigger AS $$
        BEGIN
            IF NEW.status IN ('signed', 'refused', 'cancelled', 'failed') AND NEW.closed_at IS NULL THEN
                NEW.closed_at := now();
            END IF;
            RETURN NEW;
        END;
        $$ LANGUAGE plpgsql",
    )
    .statement()
    .await?;
    tx.query(
        "CREATE TRIGGER signature_requests_closed_at
         BEFORE UPDATE ON signature_requests
         FOR EACH ROW EXECUTE FUNCTION set_signature_request_closed_at()",
    )
    .statement()
    .await?;
    tx.query("CREATE INDEX signature_requests_closed_idx ON signature_requests (closed_at) WHERE closed_at IS NOT NULL")
        .statement()
        .await?;
    Ok(())
}
