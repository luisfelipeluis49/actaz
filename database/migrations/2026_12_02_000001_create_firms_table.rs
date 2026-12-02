use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("firms", |table| {
            table.id();
            table.string("name");
            table.string("slug").unique();
            table.string("domain").nullable().unique();
            table.string("oab_registration").nullable();
            table.string("address").nullable();
            table.string("phone").nullable();
            table.string("whatsapp_number").nullable();
            table.json("faq_items").default("[]");
            table.timestamps();
        })
        .await
}
