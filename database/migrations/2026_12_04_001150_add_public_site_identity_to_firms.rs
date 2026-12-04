use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("firms", |table| {
            table.jsonb("public_site_identity").nullable();
        })
        .await
}
