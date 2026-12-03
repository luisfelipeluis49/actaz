use laravel::db::AnyTransaction;

/// Domicílio Judicial Eletrônico for client companies (#82, ADR 0020, `docs/domain/domicilio.md`).
///
/// - `domicilio_clients`: one client company (a `contacts` row with a CNPJ) and the J1 checklist.
/// - `domicilio_representatives`: the firm members the company registered in the Domicílio, with their CPF
///   (encrypted with APP_KEY; only the last two digits are stored in clear, for display).
/// - `domicilio_credentials`: the company's API credentials, one encrypted row per client (J6: never revealed).
/// - `domicilio_communications`: listing metadata only (J2). The process number is encrypted and indexed.
/// - `domicilio_openings`: the immutable log of every "Abrir teor" (J3). Plain id columns, no foreign keys, so the
///   log never blocks deleting a user or a communication; a trigger refuses UPDATE and DELETE except inside a
///   retention transaction (`actaz.erasure = 'on'`, ADR 0019): the retention delete, and re-encrypting the CPF after
///   a key rotation (no other column may change).
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("domicilio_clients", |table| {
            table.id();
            table.foreign_id("firm_id").constrained().cascade_on_delete();
            table.foreign_id("contact_id").constrained().cascade_on_delete();
            table.string("cnpj").length(14);
            table.string("legal_name");
            // `private` (pessoa jurídica de direito privado, incl. empresas públicas and sociedades de economia mista)
            // or `public` (pessoa jurídica de direito público): J4 and J5 differ.
            table.string("legal_nature").length(20).default("private");
            // J1 (1): the company generated the API credentials and registered the lawyers' CPFs as representatives.
            table.date("representation_confirmed_on").nullable();
            table.text("representation_reference").nullable();
            table.foreign_id("representation_recorded_by_id").nullable();
            table.foreign(["representation_recorded_by_id"]).references("users", ["id"]).null_on_delete();
            // J1 (2): authorization term or power of attorney with express powers (CPC Art. 105).
            table.date("authorization_signed_on").nullable();
            table.string("authorization_signed_by").nullable();
            table.text("authorization_reference").nullable();
            table.foreign_id("authorization_recorded_by_id").nullable();
            table.foreign(["authorization_recorded_by_id"]).references("users", ["id"]).null_on_delete();
            // J1 (3): the DPA clause authorizing ActaZ as processor.
            table.date("dpa_signed_on").nullable();
            table.text("dpa_reference").nullable();
            table.foreign_id("dpa_recorded_by_id").nullable();
            table.foreign(["dpa_recorded_by_id"]).references("users", ["id"]).null_on_delete();
            table.boolean("monitoring_enabled").default(false);
            table.timestamp("monitoring_changed_at").nullable();
            // The listing job's watermark: every day up to this one was listed.
            table.date("listed_through").nullable();
            table.timestamp("last_listed_at").nullable();
            table.string("last_list_error").length(120).nullable();
            // End of the client contract: credentials are hard-deleted and the 5-year period of communications
            // with no case starts (J6).
            table.date("contract_ended_on").nullable();
            table.foreign_id("created_by_id").nullable();
            table.foreign(["created_by_id"]).references("users", ["id"]).null_on_delete();
            table.timestamps();

            table.unique(["firm_id", "cnpj"]);
            table.index(["firm_id", "monitoring_enabled"]);
        })
        .await?;
    tx.query(
        "ALTER TABLE domicilio_clients ADD CONSTRAINT domicilio_clients_legal_nature_check \
         CHECK (legal_nature IN ('private', 'public'))",
    )
    .statement()
    .await?;

    tx.schema()
        .create("domicilio_representatives", |table| {
            table.id();
            table.foreign_id("firm_id").constrained().cascade_on_delete();
            table.foreign_id("domicilio_client_id").constrained().cascade_on_delete();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.text("cpf");
            table.string("cpf_hint").length(2);
            table.foreign_id("created_by_id").nullable();
            table.foreign(["created_by_id"]).references("users", ["id"]).null_on_delete();
            table.timestamps();

            table.unique(["domicilio_client_id", "user_id"]);
        })
        .await?;

    tx.schema()
        .create("domicilio_credentials", |table| {
            table.id();
            table.foreign_id("firm_id").constrained().cascade_on_delete();
            table.foreign_id("domicilio_client_id").constrained().cascade_on_delete();
            table.text("secret");
            // The institution's id returned by `GET /api/v1/eu`, sent as the `tenantId` header. Not a secret.
            table.string("tenant_id").length(64).nullable();
            table.timestamp("tested_at").nullable();
            table.boolean("test_ok").nullable();
            table.foreign_id("set_by_id").nullable();
            table.foreign(["set_by_id"]).references("users", ["id"]).null_on_delete();
            table.timestamps();

            table.unique(["domicilio_client_id"]);
        })
        .await?;

    tx.schema()
        .create("domicilio_communications", |table| {
            table.id();
            table.foreign_id("firm_id").constrained().cascade_on_delete();
            table.foreign_id("domicilio_client_id").constrained().cascade_on_delete();
            table.foreign_id("legal_case_id").nullable();
            table.foreign(["legal_case_id"]).references("legal_cases", ["id"]).null_on_delete();
            table.string("source_id").length(64);
            // `numeroProcesso` exactly as listed, encrypted (it identifies the case, sealed ones included).
            table.text("source_process");
            table.string("case_number_index").length(64).nullable();
            table.string("court_ref").length(10).nullable();
            table.string("court_name").nullable();
            table.string("court_unit").nullable();
            table.string("communication_type").length(20);
            table.string("intimation_kind").length(40).nullable();
            table.boolean("personal").nullable();
            table.boolean("sealed_at_source").default(false);
            table.integer("term_length").nullable();
            table.string("term_unit").length(20).nullable();
            table.date("sent_on");
            table.date("ciencia_due_on").nullable();
            table.string("portal_status").length(30);
            table.date("portal_ciencia_on").nullable();
            table.boolean("portal_tacit").default(false);
            table.timestamp("opening_claimed_at").nullable();
            table.timestamp("opened_at").nullable();
            table.foreign_id("opened_by_id").nullable();
            table.foreign(["opened_by_id"]).references("users", ["id"]).null_on_delete();
            table.text("content").nullable();
            table.foreign_id("djen_publication_id").nullable();
            table.foreign(["djen_publication_id"]).references("publications", ["id"]).null_on_delete();
            table.string("outcome").length(40).default("pending");
            table.foreign_id("deadline_id").nullable();
            table.foreign(["deadline_id"]).references("deadlines", ["id"]).null_on_delete();
            table.string("alert_kind").length(40).nullable();
            table.timestamp("alert_raised_at").nullable();
            table.date("suggested_task_due_on").nullable();
            table.foreign_id("task_id").nullable();
            table.foreign(["task_id"]).references("tasks", ["id"]).null_on_delete();
            table.timestamp("last_seen_at");
            table.timestamps();

            table.unique(["domicilio_client_id", "source_id"]);
            table.index(["firm_id", "outcome"]);
            table.index(["firm_id", "legal_case_id"]);
            table.index(["firm_id", "case_number_index"]);
        })
        .await?;

    tx.schema()
        .create("domicilio_openings", |table| {
            table.id();
            table.foreign_id("firm_id").constrained().cascade_on_delete();
            table.big_integer("domicilio_client_id");
            table.big_integer("domicilio_communication_id");
            // NULL with `user_pseudonym` set once the member is removed (#81 I11; ADR 0019).
            table.big_integer("user_id").nullable();
            table.text("cpf").nullable();
            table.string("user_pseudonym").length(64).nullable();
            table.string("client_cnpj").length(14);
            table.string("source_id").length(64);
            table.string("communication_type").length(20);
            table.timestamp("opened_at_utc");
            table.string("court_local_at").length(80);
            table.string("court_time_zone").length(64);
            table.date("court_local_date");
            table.integer("http_status").nullable();
            table.string("result").length(30);
            table.text("confirmation_text");

            table.index(["firm_id", "domicilio_communication_id"]);
        })
        .await?;
    tx.query(
        r#"CREATE OR REPLACE FUNCTION domicilio_openings_append_only() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF coalesce(current_setting('actaz.erasure', true), '') = 'on' THEN
        IF TG_OP = 'DELETE' THEN
            RETURN OLD;
        END IF;
        -- Re-encrypting the CPF after an APP_KEY rotation (`sealed:rotate-keys`): every other column unchanged.
        IF (to_jsonb(NEW) - 'cpf') = (to_jsonb(OLD) - 'cpf') THEN
            RETURN NEW;
        END IF;
        -- Pseudonymizing a removed member (#81 I11): user id and CPF cleared, the pseudonym set, nothing else changed.
        IF OLD.user_id IS NOT NULL AND NEW.user_id IS NULL AND NEW.cpf IS NULL
           AND OLD.user_pseudonym IS NULL AND NEW.user_pseudonym LIKE 'usuario_removido_%'
           AND (to_jsonb(NEW) - 'user_id' - 'cpf' - 'user_pseudonym')
             = (to_jsonb(OLD) - 'user_id' - 'cpf' - 'user_pseudonym') THEN
            RETURN NEW;
        END IF;
    END IF;
    RAISE EXCEPTION 'domicilio_openings is append-only';
END $$"#,
    )
    .statement()
    .await?;
    tx.query(
        "CREATE TRIGGER domicilio_openings_append_only BEFORE UPDATE OR DELETE ON domicilio_openings \
         FOR EACH ROW EXECUTE FUNCTION domicilio_openings_append_only()",
    )
    .statement()
    .await?;

    Ok(())
}
