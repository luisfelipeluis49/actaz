use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    for sql in [
        "ALTER TABLE finance_accounts DROP CONSTRAINT finance_accounts_kind_check",
        "ALTER TABLE finance_accounts ADD CONSTRAINT finance_accounts_kind_check CHECK (kind IN ('banco','caixa','transitoria_terceiros'))",
        "CREATE TABLE client_fund_receipts (
            id BIGSERIAL PRIMARY KEY, firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE RESTRICT,
            contact_id BIGINT NOT NULL, legal_case_id BIGINT, origin TEXT NOT NULL CHECK (origin IN ('levantamento','acordo','deposito','reembolso_parte_contraria','outro')),
            gross_cents BIGINT NOT NULL CHECK (gross_cents > 0), cleared_on DATE NOT NULL, description_encrypted TEXT NOT NULL,
            account_id BIGINT NOT NULL, entry_id BIGINT NOT NULL, created_by BIGINT NOT NULL, created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            UNIQUE(firm_id,id), UNIQUE(firm_id,entry_id),
            FOREIGN KEY(firm_id,contact_id) REFERENCES contacts(firm_id,id) ON DELETE RESTRICT,
            FOREIGN KEY(firm_id,legal_case_id) REFERENCES legal_cases(firm_id,id) ON DELETE RESTRICT,
            FOREIGN KEY(firm_id,account_id) REFERENCES finance_accounts(firm_id,id) ON DELETE RESTRICT,
            FOREIGN KEY(firm_id,entry_id) REFERENCES finance_entries(firm_id,id) ON DELETE RESTRICT,
            FOREIGN KEY(firm_id,created_by) REFERENCES firm_user(firm_id,id) ON DELETE RESTRICT
        )",
        "CREATE INDEX client_fund_receipts_client ON client_fund_receipts(firm_id,contact_id,cleared_on,id)",
        "CREATE TABLE fee_retention_authorizations (
            id BIGSERIAL PRIMARY KEY, firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE RESTRICT,
            contact_id BIGINT NOT NULL, legal_case_id BIGINT, kind TEXT NOT NULL CHECK(kind IN ('clausula_contratual','autorizacao_especial')),
            document_reference TEXT NOT NULL CHECK(length(btrim(document_reference)) BETWEEN 1 AND 160),
            clause_encrypted TEXT, signed_on DATE, revoked_at TIMESTAMPTZ, created_by BIGINT NOT NULL, created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
            UNIQUE(firm_id,id), FOREIGN KEY(firm_id,contact_id) REFERENCES contacts(firm_id,id) ON DELETE RESTRICT,
            FOREIGN KEY(firm_id,legal_case_id) REFERENCES legal_cases(firm_id,id) ON DELETE RESTRICT,
            FOREIGN KEY(firm_id,created_by) REFERENCES firm_user(firm_id,id) ON DELETE RESTRICT,
            CHECK ((kind='clausula_contratual' AND clause_encrypted IS NOT NULL AND signed_on IS NULL) OR
                   (kind='autorizacao_especial' AND clause_encrypted IS NULL AND signed_on IS NOT NULL))
        )",
        "CREATE TABLE client_fund_statement_counters(firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE RESTRICT, year SMALLINT NOT NULL, next_number BIGINT NOT NULL DEFAULT 1 CHECK(next_number > 0), PRIMARY KEY(firm_id,year))",
        "CREATE TABLE client_fund_statements (
            id BIGSERIAL PRIMARY KEY, firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE RESTRICT,
            contact_id BIGINT NOT NULL, year SMALLINT NOT NULL, number BIGINT NOT NULL, gross_cents BIGINT NOT NULL CHECK(gross_cents > 0),
            fees_cents BIGINT NOT NULL CHECK(fees_cents >= 0), expenses_cents BIGINT NOT NULL CHECK(expenses_cents >= 0),
            tax_cents BIGINT NOT NULL CHECK(tax_cents >= 0), net_cents BIGINT NOT NULL CHECK(net_cents >= 0),
            holding_account_id BIGINT NOT NULL, destination_account_id BIGINT NOT NULL, transferred_on DATE NOT NULL,
            proof_reference TEXT NOT NULL CHECK(length(btrim(proof_reference)) BETWEEN 1 AND 120), tax_description_encrypted TEXT,
            created_by BIGINT NOT NULL, created_at TIMESTAMPTZ NOT NULL DEFAULT now(), UNIQUE(firm_id,id), UNIQUE(firm_id,year,number),
            FOREIGN KEY(firm_id,contact_id) REFERENCES contacts(firm_id,id) ON DELETE RESTRICT,
            FOREIGN KEY(firm_id,holding_account_id) REFERENCES finance_accounts(firm_id,id) ON DELETE RESTRICT,
            FOREIGN KEY(firm_id,destination_account_id) REFERENCES finance_accounts(firm_id,id) ON DELETE RESTRICT,
            FOREIGN KEY(firm_id,created_by) REFERENCES firm_user(firm_id,id) ON DELETE RESTRICT
        )",
        "CREATE TABLE client_fund_statement_items (
            id BIGSERIAL PRIMARY KEY, firm_id BIGINT NOT NULL, statement_id BIGINT NOT NULL, receipt_id BIGINT NOT NULL,
            legal_case_id BIGINT, origin TEXT NOT NULL, cleared_on DATE NOT NULL, gross_cents BIGINT NOT NULL CHECK(gross_cents > 0),
            fee_cents BIGINT NOT NULL CHECK(fee_cents >= 0), expense_cents BIGINT NOT NULL CHECK(expense_cents >= 0),
            tax_cents BIGINT NOT NULL CHECK(tax_cents >= 0), net_cents BIGINT NOT NULL CHECK(net_cents >= 0), authorization_id BIGINT,
            fee_entry_id BIGINT, net_entry_id BIGINT,
            FOREIGN KEY(firm_id,statement_id) REFERENCES client_fund_statements(firm_id,id) ON DELETE RESTRICT,
            FOREIGN KEY(firm_id,receipt_id) REFERENCES client_fund_receipts(firm_id,id) ON DELETE RESTRICT,
            FOREIGN KEY(firm_id,legal_case_id) REFERENCES legal_cases(firm_id,id) ON DELETE RESTRICT,
            FOREIGN KEY(firm_id,authorization_id) REFERENCES fee_retention_authorizations(firm_id,id) ON DELETE RESTRICT,
            FOREIGN KEY(firm_id,fee_entry_id) REFERENCES finance_entries(firm_id,id) ON DELETE RESTRICT,
            FOREIGN KEY(firm_id,net_entry_id) REFERENCES finance_entries(firm_id,id) ON DELETE RESTRICT,
            CHECK(gross_cents = fee_cents + expense_cents + tax_cents + net_cents)
        )",
        "CREATE UNIQUE INDEX client_fund_statement_receipt_once ON client_fund_statement_items(firm_id,statement_id,receipt_id)",
        "CREATE UNIQUE INDEX client_fund_item_receipt_net_entry ON client_fund_statement_items(firm_id,net_entry_id) WHERE net_entry_id IS NOT NULL",
        "CREATE TABLE client_fund_statement_expenses(firm_id BIGINT NOT NULL, statement_id BIGINT NOT NULL, expense_id BIGINT NOT NULL, entry_id BIGINT NOT NULL, amount_cents BIGINT NOT NULL CHECK(amount_cents > 0), PRIMARY KEY(firm_id,statement_id,expense_id), UNIQUE(firm_id,expense_id), FOREIGN KEY(firm_id,statement_id) REFERENCES client_fund_statements(firm_id,id) ON DELETE RESTRICT, FOREIGN KEY(firm_id,expense_id) REFERENCES case_expenses(firm_id,id) ON DELETE RESTRICT, FOREIGN KEY(firm_id,entry_id) REFERENCES finance_entries(firm_id,id) ON DELETE RESTRICT)",
        "CREATE TABLE client_fund_bank_details(firm_id BIGINT NOT NULL, contact_id BIGINT NOT NULL, details_encrypted TEXT NOT NULL, updated_at TIMESTAMPTZ NOT NULL DEFAULT now(), PRIMARY KEY(firm_id,contact_id), FOREIGN KEY(firm_id,contact_id) REFERENCES contacts(firm_id,id) ON DELETE RESTRICT)",
        "CREATE TABLE client_fund_critical_tasks(firm_id BIGINT NOT NULL, receipt_id BIGINT NOT NULL, task_id BIGINT NOT NULL, created_at TIMESTAMPTZ NOT NULL DEFAULT now(), PRIMARY KEY(firm_id,receipt_id), FOREIGN KEY(firm_id,receipt_id) REFERENCES client_fund_receipts(firm_id,id) ON DELETE RESTRICT, FOREIGN KEY(task_id) REFERENCES tasks(id) ON DELETE RESTRICT)",
        "CREATE FUNCTION guard_client_fund_immutable() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN
                IF TG_OP='UPDATE' AND current_setting('actaz.client_fund_key_rotation',true)='on' AND
                   ((TG_TABLE_NAME='client_fund_receipts' AND (to_jsonb(NEW)->'description_encrypted') IS DISTINCT FROM (to_jsonb(OLD)->'description_encrypted') AND
                     (to_jsonb(NEW)-'description_encrypted')=(to_jsonb(OLD)-'description_encrypted')) OR
                    (TG_TABLE_NAME='client_fund_statements' AND (to_jsonb(NEW)->'tax_description_encrypted') IS DISTINCT FROM (to_jsonb(OLD)->'tax_description_encrypted') AND
                     (to_jsonb(NEW)-'tax_description_encrypted')=(to_jsonb(OLD)-'tax_description_encrypted'))) THEN RETURN NEW; END IF;
                IF TG_OP='UPDATE' AND current_setting('actaz.crm_merge',true)='on' AND
                   (to_jsonb(NEW)->'contact_id') IS DISTINCT FROM (to_jsonb(OLD)->'contact_id') AND
                   ((TG_TABLE_NAME='client_fund_receipts' AND (to_jsonb(NEW)-'contact_id')=(to_jsonb(OLD)-'contact_id')) OR
                    (TG_TABLE_NAME='client_fund_statements' AND (to_jsonb(NEW)-'contact_id')=(to_jsonb(OLD)-'contact_id'))) THEN RETURN NEW; END IF;
                RAISE EXCEPTION 'client fund financial records are immutable';
            END $$",
        "CREATE TRIGGER client_fund_statements_immutable BEFORE UPDATE OR DELETE ON client_fund_statements FOR EACH ROW EXECUTE FUNCTION guard_client_fund_immutable()",
        "CREATE TRIGGER client_fund_statements_no_truncate BEFORE TRUNCATE ON client_fund_statements FOR EACH STATEMENT EXECUTE FUNCTION guard_client_fund_immutable()",
        "CREATE TRIGGER client_fund_statement_items_immutable BEFORE UPDATE OR DELETE ON client_fund_statement_items FOR EACH ROW EXECUTE FUNCTION guard_client_fund_immutable()",
        "CREATE TRIGGER client_fund_statement_items_no_truncate BEFORE TRUNCATE ON client_fund_statement_items FOR EACH STATEMENT EXECUTE FUNCTION guard_client_fund_immutable()",
        "CREATE TRIGGER client_fund_receipts_immutable BEFORE UPDATE OR DELETE ON client_fund_receipts FOR EACH ROW EXECUTE FUNCTION guard_client_fund_immutable()",
        "CREATE TRIGGER client_fund_receipts_no_truncate BEFORE TRUNCATE ON client_fund_receipts FOR EACH STATEMENT EXECUTE FUNCTION guard_client_fund_immutable()",
        "CREATE TRIGGER client_fund_statement_expenses_immutable BEFORE UPDATE OR DELETE ON client_fund_statement_expenses FOR EACH ROW EXECUTE FUNCTION guard_client_fund_immutable()",
        "CREATE TRIGGER client_fund_statement_expenses_no_truncate BEFORE TRUNCATE ON client_fund_statement_expenses FOR EACH STATEMENT EXECUTE FUNCTION guard_client_fund_immutable()",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}
