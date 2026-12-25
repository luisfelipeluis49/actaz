use laravel::db::Transaction;

/// A won or lost opportunity keeps the person it had when a membership ends or loses its lawyer profile, as all closed
/// work does (#519, `docs/domain/retention.md` §4). Only open ones are left without a person for somebody to take over.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE OR REPLACE FUNCTION clear_ineligible_opportunity_assignments() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
            IF NOT NEW.active OR NOT EXISTS (
                SELECT 1 FROM profiles WHERE id = NEW.profile_id AND name IN ('Administrator', 'AutonomousLawyer')
            ) THEN
                UPDATE opportunities SET responsible_member_id = NULL, updated_at = CURRENT_TIMESTAMP
                WHERE firm_id = NEW.firm_id AND responsible_member_id = NEW.id AND status = 'open';
            END IF;
            RETURN NEW;
         END;
         $$",
    )
    .statement()
    .await?;
    Ok(())
}
