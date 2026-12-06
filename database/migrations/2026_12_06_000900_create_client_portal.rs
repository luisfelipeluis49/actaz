use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("portal_accesses", |table| {
            table.id();
            table.foreign_id("firm_id").constrained().cascade_on_delete();
            table.big_integer("contact_id");
            table.string("status").length(32).default("convidado");
            table.big_integer("invited_by_id").nullable();
            table.timestamp("invited_at").nullable();
            table.timestamp("activated_at").nullable();
            table.timestamp("suspended_at").nullable();
            table.timestamp("revoked_at").nullable();
            table.timestamp("last_login_at").nullable();
            table.string("legal_basis").length(32).default("lgpd_7_v");
            table.string("privacy_notice_version").length(32).nullable();
            table.timestamp("privacy_acknowledged_at").nullable();
            table.timestamps();

            table.unique(["firm_id", "contact_id"]);
        })
        .await?;

    tx.query(
        "ALTER TABLE portal_accesses
         ADD CONSTRAINT portal_accesses_invited_by_fk
         FOREIGN KEY (invited_by_id) REFERENCES users(id) ON DELETE SET NULL,
         ADD CONSTRAINT portal_accesses_contact_firm_fk
         FOREIGN KEY (firm_id, contact_id) REFERENCES contacts(firm_id, id) ON DELETE CASCADE,
         ADD CONSTRAINT portal_accesses_status_check
         CHECK (status IN ('convidado', 'ativo', 'suspenso', 'revogado'))",
    )
    .statement()
    .await?;

    tx.schema()
        .create("portal_login_tokens", |table| {
            table.id();
            table.foreign_id("firm_id").constrained().cascade_on_delete();
            table.big_integer("contact_id");
            table.string("email_hash").length(64);
            table.string("magic_token_hash").length(64).unique();
            table.string("otp_code_hash").length(64);
            table.integer("attempt_count").default(0);
            table.timestamp("expires_at");
            table.timestamp("consumed_at").nullable();
            table.timestamp("created_at").use_current();

            table.index(["firm_id", "contact_id"]);
            table.index(["firm_id", "email_hash"]);
            table.index(["expires_at"]);
        })
        .await?;

    tx.query(
        "ALTER TABLE portal_login_tokens
         ADD CONSTRAINT portal_login_tokens_contact_firm_fk
         FOREIGN KEY (firm_id, contact_id) REFERENCES contacts(firm_id, id) ON DELETE CASCADE",
    )
    .statement()
    .await?;

    tx.schema()
        .create("portal_sessions", |table| {
            table.id();
            table.foreign_id("firm_id").constrained().cascade_on_delete();
            table.big_integer("contact_id");
            table.string("token_hash").length(64).unique();
            table.text("ip_address_encrypted").nullable();
            table.text("user_agent_encrypted").nullable();
            table.timestamp("last_activity_at");
            table.timestamp("expires_at");
            table.timestamp("revoked_at").nullable();
            table.timestamps();

            table.index(["firm_id", "contact_id"]);
            table.index(["expires_at"]);
        })
        .await?;

    tx.query(
        "ALTER TABLE portal_sessions
         ADD CONSTRAINT portal_sessions_contact_firm_fk
         FOREIGN KEY (firm_id, contact_id) REFERENCES contacts(firm_id, id) ON DELETE CASCADE",
    )
    .statement()
    .await?;

    tx.schema()
        .create("portal_audit_logs", |table| {
            table.id();
            table.foreign_id("firm_id").constrained().cascade_on_delete();
            table.big_integer("contact_id").nullable();
            table.big_integer("legal_case_id").nullable();
            table.big_integer("actor_user_id").nullable();
            table.string("action").length(100);
            table.text("ip_address_encrypted").nullable();
            table.text("user_agent_encrypted").nullable();
            table.json("metadata").default("{}");
            table.timestamp("created_at").use_current();

            table.index(["firm_id", "created_at"]);
            table.index(["firm_id", "contact_id"]);
        })
        .await?;

    tx.query(
        "CREATE OR REPLACE FUNCTION reject_portal_audit_log_mutation() RETURNS TRIGGER AS $$
         BEGIN
             IF current_setting('actaz.erasure', true) = 'on'
                OR current_setting('actaz.crm_erasure', true) = 'on'
                OR current_setting('actaz.portal_key_rotation', true) = 'on' THEN
                 IF TG_OP = 'DELETE' THEN
                     RETURN OLD;
                 END IF;
                 RETURN NEW;
             END IF;
             RAISE EXCEPTION 'portal_audit_logs is append-only';
         END;
         $$ LANGUAGE plpgsql",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE TRIGGER portal_audit_logs_append_only
         BEFORE UPDATE OR DELETE ON portal_audit_logs
         FOR EACH ROW EXECUTE FUNCTION reject_portal_audit_log_mutation()",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE TRIGGER portal_audit_logs_no_truncate
         BEFORE TRUNCATE ON portal_audit_logs
         FOR EACH STATEMENT EXECUTE FUNCTION reject_portal_audit_log_mutation()",
    )
    .statement()
    .await?;

    // Opt-in portal visibility columns on existing tables
    tx.query(
        "ALTER TABLE legal_cases
         ADD COLUMN portal_enabled BOOLEAN NOT NULL DEFAULT FALSE,
         ADD COLUMN portal_status_summary_encrypted TEXT NULL,
         ADD CONSTRAINT legal_cases_sealed_never_portal_check CHECK (NOT (is_sealed AND portal_enabled))",
    )
    .statement()
    .await?;

    tx.query(
        "ALTER TABLE publications
         ADD COLUMN portal_visible BOOLEAN NOT NULL DEFAULT FALSE,
         ADD COLUMN portal_summary_encrypted TEXT NULL,
         ADD COLUMN portal_summary_draft_encrypted TEXT NULL,
         ADD COLUMN portal_summary_approved_by_id BIGINT NULL REFERENCES users(id) ON DELETE SET NULL,
         ADD COLUMN portal_summary_approved_at TIMESTAMPTZ NULL",
    )
    .statement()
    .await?;

    tx.query(
        "ALTER TABLE deadlines
         ADD COLUMN portal_visible BOOLEAN NOT NULL DEFAULT FALSE",
    )
    .statement()
    .await?;

    tx.query(
        "ALTER TABLE document_requirements
         ADD COLUMN portal_requested BOOLEAN NOT NULL DEFAULT FALSE,
         ADD COLUMN portal_instruction_encrypted TEXT NULL,
         ADD COLUMN portal_due_on DATE NULL,
         ADD COLUMN portal_client_message_encrypted TEXT NULL,
         ADD COLUMN portal_notified_at TIMESTAMPTZ NULL",
    )
    .statement()
    .await?;

    Ok(())
}
