use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    // Allow all unified capture channels and whatsapp_messaging consent purpose in contact_consents.
    tx.query(
        "ALTER TABLE contact_consents
         DROP CONSTRAINT IF EXISTS contact_consents_channel_check,
         ADD CONSTRAINT contact_consents_channel_check
             CHECK (channel IN ('website_form', 'website_chatbot', 'whatsapp', 'client_portal', 'manual', 'telefone', 'presencial', 'staff')),
         DROP CONSTRAINT IF EXISTS contact_consents_purpose_check,
         ADD CONSTRAINT contact_consents_purpose_check
             CHECK (purpose IN ('service_sensitive_data', 'newsletter', 'whatsapp_messaging')),
         DROP CONSTRAINT IF EXISTS contact_consents_check1,
         ADD CONSTRAINT contact_consents_check1
             CHECK ((status = 'revoked' AND purpose = 'service_sensitive_data'
                     AND disposition IS NOT NULL AND disposition IN ('cleared', 'retained_art_11_ii_d'))
                 OR ((status = 'active' OR purpose IN ('newsletter', 'whatsapp_messaging')) AND disposition IS NULL))",
    )
    .statement()
    .await?;

    // Store entry_point on contact_interactions for source attribution without duplicating message text.
    tx.query(
        "ALTER TABLE contact_interactions
         ADD COLUMN IF NOT EXISTS entry_point VARCHAR(128)",
    )
    .statement()
    .await?;

    // Unified multichannel capture inbox entries (no plaintext or duplicate message text).
    tx.schema()
        .create("channel_capture_entries", |table| {
            table.id();
            table.foreign_id("firm_id").constrained().cascade_on_delete();
            table.big_integer("contact_id");
            table.big_integer("interaction_id").nullable();
            table.string("channel").length(32);
            table.string("entry_point").length(128).nullable();
            table.string("external_id").length(191).nullable();
            table.big_integer("whatsapp_thread_id").nullable();
            table.big_integer("portal_requirement_id").nullable();
            table.string("status").length(24).default("pending");
            table.big_integer("assigned_user_id").nullable();
            table.big_integer("assigned_by_user_id").nullable();
            table.timestamp("assigned_at").nullable();
            table.big_integer("handled_by_user_id").nullable();
            table.timestamp("handled_at").nullable();
            table.boolean("potential_duplicate").default(false);
            table.jsonb("duplicate_candidate_ids").default("[]");
            table.boolean("needs_human_reply").default(false);
            table.string("matched_by").length(24).nullable();
            table.big_integer("revision").default(1);
            table.timestamp("captured_at");
            table.timestamps();

            table.unique(["firm_id", "channel", "external_id"]);
            table.index(["firm_id", "captured_at", "id"]);
            table.index(["firm_id", "channel", "status"]);
            table.index(["firm_id", "contact_id"]);
            table.index(["firm_id", "assigned_user_id"]);
        })
        .await?;

    tx.query(
        "ALTER TABLE channel_capture_entries
         ADD CONSTRAINT channel_capture_entries_contact_firm_fk
             FOREIGN KEY (firm_id, contact_id) REFERENCES contacts(firm_id, id) ON DELETE CASCADE,
         ADD CONSTRAINT channel_capture_entries_whatsapp_thread_fk
             FOREIGN KEY (whatsapp_thread_id) REFERENCES whatsapp_threads(id) ON DELETE SET NULL,
         ADD CONSTRAINT channel_capture_entries_portal_req_fk
             FOREIGN KEY (portal_requirement_id) REFERENCES document_requirements(id) ON DELETE SET NULL,
         ADD CONSTRAINT channel_capture_entries_assigned_user_fk
             FOREIGN KEY (assigned_user_id) REFERENCES users(id) ON DELETE SET NULL,
         ADD CONSTRAINT channel_capture_entries_assigned_by_fk
             FOREIGN KEY (assigned_by_user_id) REFERENCES users(id) ON DELETE SET NULL,
         ADD CONSTRAINT channel_capture_entries_handled_by_fk
             FOREIGN KEY (handled_by_user_id) REFERENCES users(id) ON DELETE SET NULL,
         ADD CONSTRAINT channel_capture_entries_channel_check
             CHECK (channel IN ('manual', 'website_form', 'website_chatbot', 'whatsapp', 'client_portal')),
         ADD CONSTRAINT channel_capture_entries_status_check
             CHECK (status IN ('pending', 'handled'))",
    )
    .statement()
    .await?;

    // Keep interaction_id nullable on deletion without a PostgreSQL FK so TRUNCATE triggers still fire first.
    tx.query(
        "CREATE FUNCTION clear_capture_entry_interaction() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
            UPDATE channel_capture_entries
            SET interaction_id = NULL
            WHERE firm_id = OLD.firm_id AND interaction_id = OLD.id;
            RETURN OLD;
         END;
         $$",
    )
    .statement()
    .await?;
    tx.query(
        "CREATE TRIGGER contact_interactions_clear_capture_entry
         AFTER DELETE ON contact_interactions
         FOR EACH ROW EXECUTE FUNCTION clear_capture_entry_interaction()",
    )
    .statement()
    .await?;

    // Atomic per-firm, per-channel, per-source, per-hour capture cap windows.
    tx.query(
        "CREATE TABLE channel_capture_hourly_caps (
            firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE CASCADE,
            channel VARCHAR(32) NOT NULL CHECK (channel IN ('manual', 'website_form', 'website_chatbot', 'whatsapp', 'client_portal')),
            source_key VARCHAR(128) NOT NULL,
            window_hour TIMESTAMPTZ NOT NULL,
            created_count INTEGER NOT NULL DEFAULT 0 CHECK (created_count >= 0),
            PRIMARY KEY (firm_id, channel, source_key, window_hour)
        )",
    )
    .statement()
    .await?;

    Ok(())
}
