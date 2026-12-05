use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    for sql in [
        "ALTER TABLE firms ADD COLUMN boleto_liberado BOOLEAN NOT NULL DEFAULT FALSE,
            ADD COLUMN boleto_confirmed_on DATE,
            ADD COLUMN boleto_confirmation_reference VARCHAR(120),
            ADD CONSTRAINT firms_boleto_gate_check CHECK
              ((boleto_liberado AND boleto_confirmed_on IS NOT NULL AND boleto_confirmation_reference IS NOT NULL)
                OR (NOT boleto_liberado AND boleto_confirmed_on IS NULL AND boleto_confirmation_reference IS NULL)),
            ADD CONSTRAINT firms_boleto_reference_check CHECK
              (boleto_confirmation_reference IS NULL OR length(btrim(boleto_confirmation_reference)) BETWEEN 1 AND 120)",
        "CREATE TABLE payment_provider_connections (
            id BIGSERIAL PRIMARY KEY,
            public_id UUID NOT NULL UNIQUE DEFAULT gen_random_uuid(),
            firm_id BIGINT NOT NULL UNIQUE REFERENCES firms(id) ON DELETE RESTRICT,
            provider TEXT NOT NULL CHECK (provider IN ('asaas','efi')),
            environment TEXT NOT NULL CHECK (environment IN ('sandbox','producao')),
            credentials_encrypted TEXT NOT NULL,
            webhook_token_encrypted TEXT NOT NULL,
            settlement_account_id BIGINT NOT NULL,
            status TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active','disconnected')),
            created_by BIGINT NOT NULL,
            credentials_updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            UNIQUE (firm_id,id),
            FOREIGN KEY (firm_id,settlement_account_id) REFERENCES finance_accounts(firm_id,id) ON DELETE RESTRICT,
            FOREIGN KEY (firm_id,created_by) REFERENCES firm_user(firm_id,id) ON DELETE RESTRICT
        )",
        "CREATE TABLE finance_contact_documents (
            firm_id BIGINT NOT NULL,
            contact_id BIGINT NOT NULL,
            document_kind TEXT NOT NULL CHECK (document_kind IN ('cpf','cnpj')),
            document_encrypted TEXT NOT NULL,
            updated_by BIGINT NOT NULL,
            updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            PRIMARY KEY (firm_id,contact_id),
            FOREIGN KEY (firm_id,contact_id) REFERENCES contacts(firm_id,id) ON DELETE RESTRICT,
            FOREIGN KEY (firm_id,updated_by) REFERENCES firm_user(firm_id,id) ON DELETE RESTRICT
        )",
        "CREATE TABLE finance_charges (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL,
            connection_id BIGINT NOT NULL,
            title_id BIGINT NOT NULL,
            provider TEXT NOT NULL CHECK (provider IN ('asaas','efi')),
            provider_charge_id TEXT,
            kind TEXT NOT NULL CHECK (kind IN ('boleto','pix')),
            amount_cents BIGINT NOT NULL CHECK (amount_cents > 0),
            due_on DATE NOT NULL,
            status TEXT NOT NULL CHECK (status IN ('criando','pendente','confirmado','recebido','cancelado','refundado','erro')),
            payment_payload_encrypted TEXT,
            generic_description TEXT NOT NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            UNIQUE (firm_id,id), UNIQUE (firm_id,provider,provider_charge_id),
            FOREIGN KEY (firm_id,connection_id) REFERENCES payment_provider_connections(firm_id,id) ON DELETE RESTRICT,
            FOREIGN KEY (firm_id,title_id) REFERENCES finance_titles(firm_id,id) ON DELETE RESTRICT
        )",
        "CREATE UNIQUE INDEX finance_charges_one_active_per_title ON finance_charges(firm_id,title_id)
            WHERE status IN ('criando','pendente','confirmado')",
        "CREATE TABLE payment_webhook_inbox (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL,
            connection_id BIGINT NOT NULL,
            provider TEXT NOT NULL CHECK (provider IN ('asaas','efi')),
            provider_event_id TEXT NOT NULL,
            payload_encrypted TEXT NOT NULL,
            status TEXT NOT NULL DEFAULT 'pendente' CHECK (status IN ('pendente','processado','ignorado','erro')),
            attempts SMALLINT NOT NULL DEFAULT 0 CHECK (attempts BETWEEN 0 AND 8),
            last_error_code TEXT,
            next_attempt_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            received_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            processed_at TIMESTAMPTZ,
            UNIQUE (firm_id,provider,provider_event_id),
            FOREIGN KEY (firm_id,connection_id) REFERENCES payment_provider_connections(firm_id,id) ON DELETE RESTRICT
        )",
        "CREATE INDEX payment_webhook_inbox_pending ON payment_webhook_inbox(status,received_at,id) WHERE status='pendente'",
        "CREATE TABLE finance_charge_settlements (
            id BIGSERIAL PRIMARY KEY,
            firm_id BIGINT NOT NULL,
            charge_id BIGINT NOT NULL,
            provider TEXT NOT NULL,
            provider_payment_id TEXT NOT NULL,
            kind TEXT NOT NULL CHECK (kind IN ('receipt','fee')),
            entry_id BIGINT NOT NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            UNIQUE (firm_id,provider,provider_payment_id,kind),
            FOREIGN KEY (firm_id,charge_id) REFERENCES finance_charges(firm_id,id) ON DELETE RESTRICT,
            FOREIGN KEY (firm_id,entry_id) REFERENCES finance_entries(firm_id,id) ON DELETE RESTRICT
        )",
        "INSERT INTO finance_categories(firm_id,code,name,nature)
            SELECT id,'tarifas_bancarias','Tarifas bancárias','despesa' FROM firms
            ON CONFLICT(firm_id,code) DO NOTHING",
        "CREATE FUNCTION seed_payment_fee_category() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN
                INSERT INTO finance_categories(firm_id,code,name,nature)
                VALUES(NEW.id,'tarifas_bancarias','Tarifas bancárias','despesa')
                ON CONFLICT(firm_id,code) DO NOTHING;
                RETURN NEW;
            END;
        $$",
        "CREATE TRIGGER firms_seed_payment_fee_category AFTER INSERT ON firms
            FOR EACH ROW EXECUTE FUNCTION seed_payment_fee_category()",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}
