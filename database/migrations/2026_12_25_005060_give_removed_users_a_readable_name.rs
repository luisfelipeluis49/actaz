use laravel::db::Transaction;

/// A removed person was shown as `usuario_removido_<uuid>` on every page. The pseudonym stays in the e-mail, which is on
/// no page of the work; the name becomes "Usuário removido (3f2a)", as in `support::pseudonym::readable_name`.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "UPDATE users SET name = 'Usuário removido (' || substr(name, 18, 4) || ')'
         WHERE deleted_at IS NOT NULL AND name LIKE 'usuario\\_removido\\_%'",
    )
    .update()
    .await?;
    Ok(())
}
