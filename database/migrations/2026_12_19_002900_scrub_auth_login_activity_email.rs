use laravel::db::Transaction;

/// Strips `email` from already-written `auth.login` activity_log entries and records `user_id` instead (#228).
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "UPDATE activity_log
         SET metadata = ((metadata::jsonb - 'email') || CASE
             WHEN user_id IS NOT NULL THEN jsonb_build_object('user_id', user_id)
             ELSE '{}'::jsonb
         END)::json
         WHERE action = 'auth.login'
           AND jsonb_typeof(metadata::jsonb) = 'object'
           AND metadata::jsonb ? 'email'",
    )
    .statement()
    .await?;

    Ok(())
}
