use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    // Fix composite FKs on whatsapp_threads / whatsapp_messages so ON DELETE SET NULL
    // only clears contact_id instead of attempting to null NOT NULL firm_id.
    tx.query(
        "ALTER TABLE whatsapp_threads
         DROP CONSTRAINT whatsapp_threads_contact_firm_fk,
         ADD CONSTRAINT whatsapp_threads_contact_firm_fk
         FOREIGN KEY (firm_id, contact_id) REFERENCES contacts(firm_id, id) ON DELETE SET NULL (contact_id)",
    )
    .statement()
    .await?;

    tx.query(
        "ALTER TABLE whatsapp_messages
         DROP CONSTRAINT whatsapp_messages_contact_firm_fk,
         ADD CONSTRAINT whatsapp_messages_contact_firm_fk
         FOREIGN KEY (firm_id, contact_id) REFERENCES contacts(firm_id, id) ON DELETE SET NULL (contact_id)",
    )
    .statement()
    .await?;

    // Atomic per-firm, per-phone hourly assistant turn cap (flood guard before LLM calls).
    tx.schema()
        .create("whatsapp_hourly_turn_caps", |table| {
            table.foreign_id("firm_id").constrained().cascade_on_delete();
            table.string("phone_hash").length(64);
            table.timestamp("bucket_start");
            table.integer("turn_count").default(0);
            table.primary(["firm_id", "phone_hash", "bucket_start"]);
        })
        .await?;

    Ok(())
}
