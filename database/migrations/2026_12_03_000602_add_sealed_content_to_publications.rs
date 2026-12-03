use laravel::db::AnyTransaction;

/// Publications of sealed cases (#28 with #27, ADR 0014). While a publication is linked to a sealed case, its text,
/// payload and CNJ number live only here, encrypted with APP_KEY; the plain columns hold empty placeholders.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("publications", |table| {
            table.text("sealed_content").nullable();
        })
        .await?;

    tx.schema()
        .alter("publication_revisions", |table| {
            table.text("sealed_payload").nullable();
        })
        .await
}
