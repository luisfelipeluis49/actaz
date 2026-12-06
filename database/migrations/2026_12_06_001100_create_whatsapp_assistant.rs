use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("whatsapp_connections", |table| {
            table.id();
            table.foreign_id("firm_id").constrained().cascade_on_delete();
            table.unique(["firm_id"]);
            table.string("waba_id").length(64);
            table.string("phone_number_id").length(64).unique();
            table.string("display_phone_number").length(32).nullable();
            table.text("access_token_encrypted");
            table.text("verify_token_encrypted");
            table.string("status").length(32).default("connected");
            table.big_integer("revision").default(1);
            table.big_integer("configured_by_user_id").nullable();
            table.timestamp("configured_at").nullable();
            table.timestamp("last_webhook_at").nullable();
            table.string("last_error_code").length(64).nullable();
            table.timestamps();
        })
        .await?;

    tx.query(
        "ALTER TABLE whatsapp_connections
         ADD CONSTRAINT whatsapp_connections_configured_by_fk
         FOREIGN KEY (configured_by_user_id) REFERENCES users(id) ON DELETE SET NULL,
         ADD CONSTRAINT whatsapp_connections_status_check
         CHECK (status IN ('connected', 'disconnected', 'error'))",
    )
    .statement()
    .await?;

    tx.schema()
        .create("whatsapp_webhook_events", |table| {
            table.id();
            table.foreign_id("firm_id").constrained().cascade_on_delete();
            table.string("wamid").length(128);
            table.string("phone_number_id").length(64);
            table.string("phone_hash").length(64).nullable();
            table.text("payload_encrypted");
            table.timestamp("event_timestamp");
            table.string("status").length(32).default("queued");
            table.integer("attempts").default(0);
            table.string("last_error").length(255).nullable();
            table.timestamp("processed_at").nullable();
            table.timestamps();

            table.unique(["firm_id", "wamid"]);
            table.index(["firm_id", "status", "event_timestamp"]);
            table.index(["firm_id", "phone_hash"]);
        })
        .await?;

    tx.query(
        "ALTER TABLE whatsapp_webhook_events
         ADD CONSTRAINT whatsapp_webhook_events_status_check
         CHECK (status IN ('queued', 'processing', 'processed', 'failed'))",
    )
    .statement()
    .await?;

    tx.schema()
        .create("whatsapp_threads", |table| {
            table.id();
            table.foreign_id("firm_id").constrained().cascade_on_delete();
            table.big_integer("contact_id").nullable();
            table.string("phone_hash").length(64);
            table.text("phone_encrypted");
            table.text("contact_name_encrypted").nullable();
            table.timestamp("opted_in_at").nullable();
            table.timestamp("opted_out_at").nullable();
            table.timestamp("window_expires_at").nullable();
            table.timestamp("last_inbound_at").nullable();
            table.timestamp("last_message_at").nullable();
            table.boolean("needs_human_attention").default(false);
            table.text("ai_intake_state_encrypted").nullable();
            table.timestamps();

            table.unique(["firm_id", "phone_hash"]);
            table.index(["firm_id", "contact_id"]);
            table.index(["firm_id", "last_message_at"]);
        })
        .await?;

    tx.query(
        "ALTER TABLE whatsapp_threads
         ADD CONSTRAINT whatsapp_threads_contact_firm_fk
         FOREIGN KEY (firm_id, contact_id) REFERENCES contacts(firm_id, id) ON DELETE SET NULL",
    )
    .statement()
    .await?;

    tx.schema()
        .create("whatsapp_messages", |table| {
            table.id();
            table.foreign_id("firm_id").constrained().cascade_on_delete();
            table.big_integer("thread_id");
            table.big_integer("contact_id").nullable();
            table.string("wamid").length(128).nullable();
            table.string("direction").length(16);
            table.string("message_type").length(32).default("text");
            table.string("sender_kind").length(16);
            table.big_integer("sender_user_id").nullable();
            table.text("body_encrypted");
            table.string("template_name").length(128).nullable();
            table.timestamp("window_expires_at").nullable();
            table.timestamp("event_timestamp");
            table.string("delivery_status").length(32).default("received");
            table.string("error_code").length(64).nullable();
            table.timestamps();

            table.index(["firm_id", "thread_id", "event_timestamp"]);
            table.index(["firm_id", "contact_id"]);
            table.unique(["firm_id", "wamid"]);
        })
        .await?;

    tx.query(
        "ALTER TABLE whatsapp_messages
         ADD CONSTRAINT whatsapp_messages_thread_fk
         FOREIGN KEY (thread_id) REFERENCES whatsapp_threads(id) ON DELETE CASCADE,
         ADD CONSTRAINT whatsapp_messages_contact_firm_fk
         FOREIGN KEY (firm_id, contact_id) REFERENCES contacts(firm_id, id) ON DELETE SET NULL,
         ADD CONSTRAINT whatsapp_messages_sender_user_fk
         FOREIGN KEY (sender_user_id) REFERENCES users(id) ON DELETE SET NULL,
         ADD CONSTRAINT whatsapp_messages_direction_check
         CHECK (direction IN ('inbound', 'outbound')),
         ADD CONSTRAINT whatsapp_messages_message_type_check
         CHECK (message_type IN ('text', 'template', 'fallback', 'media')),
         ADD CONSTRAINT whatsapp_messages_sender_kind_check
         CHECK (sender_kind IN ('contact', 'assistant', 'staff', 'system'))",
    )
    .statement()
    .await?;

    Ok(())
}
