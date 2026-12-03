use laravel::db::AnyTransaction;

/// Retention and erasure of the sealed-case view log (#105, ADR 0019). `docs/domain/retention.md`.
///
/// - The view log keeps ids, not restricting foreign keys: deleting a user or a case no longer fails because of it.
///   `firm_id` keeps its foreign key (tenancy rule, AGENTS.md §3).
/// - `user_pseudonym` holds `usuario_removido_<uuid>` once the viewer was removed from the firm; `user_id` is then
///   `NULL`, so the row no longer points at a person.
/// - The trigger still refuses every ordinary `UPDATE` and `DELETE`. It allows exactly two writes, and only inside
///   a transaction that set `actaz.erasure = 'on'` (`set_config(..., true)`, transaction-local):
///   1. the pseudonymization: `user_id` becomes `NULL` and `user_pseudonym` goes from `NULL` to
///      `usuario_removido_…`, every other column unchanged;
///   2. the expiry: deleting a row whose view is more than 5 years old (America/Sao_Paulo dates) and whose case,
///      if it still exists, was finally archived (`status` closed/archived with `closed_on`) more than 5 years ago.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query("ALTER TABLE sealed_case_views DROP CONSTRAINT IF EXISTS sealed_case_views_legal_case_id_foreign")
        .statement()
        .await?;
    tx.query("ALTER TABLE sealed_case_views DROP CONSTRAINT IF EXISTS sealed_case_views_user_id_foreign")
        .statement()
        .await?;
    tx.query("ALTER TABLE sealed_case_views ALTER COLUMN user_id DROP NOT NULL")
        .statement()
        .await?;
    tx.schema()
        .alter("sealed_case_views", |table| {
            table.string("user_pseudonym").length(80).nullable();
        })
        .await?;
    tx.query(
        "ALTER TABLE sealed_case_views ADD CONSTRAINT sealed_case_views_viewer_present \
         CHECK (user_id IS NOT NULL OR user_pseudonym IS NOT NULL)",
    )
    .statement()
    .await?;

    tx.query(
        r#"CREATE OR REPLACE FUNCTION sealed_case_views_append_only() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    today date := (now() AT TIME ZONE 'America/Sao_Paulo')::date;
    cutoff date := ((now() AT TIME ZONE 'America/Sao_Paulo')::date - interval '5 years')::date;
BEGIN
    IF coalesce(current_setting('actaz.erasure', true), '') <> 'on' THEN
        RAISE EXCEPTION 'sealed_case_views is append-only';
    END IF;

    IF TG_OP = 'UPDATE' THEN
        IF OLD.user_pseudonym IS NULL
           AND NEW.user_pseudonym LIKE 'usuario\_removido\_%'
           AND NEW.user_id IS NULL
           AND NEW.id = OLD.id
           AND NEW.firm_id = OLD.firm_id
           AND NEW.legal_case_id = OLD.legal_case_id
           AND NEW.surface = OLD.surface
           AND NEW.viewed_at = OLD.viewed_at THEN
            RETURN NEW;
        END IF;
        RAISE EXCEPTION 'sealed_case_views: only the pseudonymization of a removed user may change a row';
    END IF;

    -- `viewed_at` is a UTC `timestamp without time zone`.
    -- DELETE: only expired rows (5 years after the view, or after the case's final archiving, whichever is later).
    IF (OLD.viewed_at AT TIME ZONE 'UTC' AT TIME ZONE 'America/Sao_Paulo')::date < cutoff
       AND NOT EXISTS (
           SELECT 1 FROM legal_cases c
           WHERE c.id = OLD.legal_case_id
             AND NOT (c.status IN ('closed', 'archived') AND c.closed_on IS NOT NULL AND c.closed_on < cutoff)
       ) THEN
        RETURN OLD;
    END IF;
    RAISE EXCEPTION 'sealed_case_views: row % is still within its retention period (today %)', OLD.id, today;
END $$"#,
    )
    .statement()
    .await?;

    Ok(())
}
