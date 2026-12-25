use laravel::db::Transaction;

/// Keeps a deadline from reaching a person at the moment when they are removed from the firm (#519, ADR 0019).
///
/// The removal locks the membership, hands the deadlines over and commits. A request that assigns a deadline to the
/// same person at that time waits here for the lock, and then finds the membership removed.
///
/// Code that takes the person from somewhere else, such as the responsible lawyer of a case, must ask first whether they
/// are still active (`LegalCase::active_responsible`). Otherwise this refusal loses the whole deadline.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    for statement in [
        "CREATE FUNCTION refuse_deadline_of_removed_member() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
            -- The same order as the removal, firm first: the foreign key would lock the firm only after this trigger,
            -- and the two would wait for each other.
            PERFORM 1 FROM firms WHERE id = NEW.firm_id FOR KEY SHARE;
            PERFORM 1 FROM firm_user
            WHERE firm_id = NEW.firm_id AND user_id = NEW.assignee_id FOR SHARE;
            IF EXISTS (
                SELECT 1 FROM firm_user
                WHERE firm_id = NEW.firm_id AND user_id = NEW.assignee_id AND removed_at IS NOT NULL
            ) THEN
                RAISE EXCEPTION 'The assignee was removed from the firm' USING ERRCODE = '23514';
            END IF;
            RETURN NEW;
         END;
         $$",
        "CREATE TRIGGER deadlines_refuse_removed_assignee_on_insert BEFORE INSERT ON deadlines
            FOR EACH ROW WHEN (NEW.assignee_id IS NOT NULL)
            EXECUTE FUNCTION refuse_deadline_of_removed_member()",
        "CREATE TRIGGER deadlines_refuse_removed_assignee_on_update BEFORE UPDATE OF assignee_id ON deadlines
            FOR EACH ROW WHEN (NEW.assignee_id IS NOT NULL AND NEW.assignee_id IS DISTINCT FROM OLD.assignee_id)
            EXECUTE FUNCTION refuse_deadline_of_removed_member()",
    ] {
        tx.query(statement).statement().await?;
    }
    Ok(())
}
