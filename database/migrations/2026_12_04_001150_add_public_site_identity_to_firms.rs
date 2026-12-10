use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("firms", |table| {
            table.jsonb("public_site_identity").nullable();
        })
        .await
}
