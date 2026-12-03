use laravel::db::AnyTransaction;

/// Retention, user removal and lifting the secrecy (#105, ADR 0019). Every new column is nullable, so existing rows,
/// factories and parallel branches keep working.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    // Removing a member is a soft delete (#81 F5 item 7, I11). `deleted_at` is set when the person has no active
    // membership left; the row's name and email are then replaced by `usuario_removido_<uuid>`.
    tx.schema()
        .alter("users", |table| {
            table.timestamp("deleted_at").nullable();
        })
        .await?;
    tx.schema()
        .alter("firm_user", |table| {
            table.timestamp("removed_at").nullable();
        })
        .await?;

    // Lifting the secrecy (#81 F6): the date of the court's decision and the decision itself (encrypted with
    // APP_KEY: it is entered while the case is still sealed). The case stays sealed until someone confirms the
    // release to the whole firm.
    tx.schema()
        .alter("legal_cases", |table| {
            table.date("secrecy_lifted_on").nullable();
            table.text("secrecy_lift_decision").nullable();
        })
        .await?;

    // Publication text past its retention period is scrubbed, not deleted, so deadlines and reviews keep their link.
    tx.schema()
        .alter("publications", |table| {
            table.timestamp("content_purged_at").nullable();
        })
        .await?;

    // Whose personal court login this is: deleted when that member leaves the firm (#81 F5). `NULL` = a firm login.
    tx.schema()
        .alter("court_credentials", |table| {
            table.foreign_id("holder_user_id").nullable();
            table.foreign(["holder_user_id"]).references("users", ["id"]).null_on_delete();
        })
        .await?;

    Ok(())
}
