//! Accounts payable and receivable titles and settlements (#47).
use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    for sql in [
        "CREATE TABLE finance_titles (
            id BIGSERIAL PRIMARY KEY, firm_id BIGINT NOT NULL REFERENCES firms(id) ON DELETE CASCADE,
            kind TEXT NOT NULL CHECK (kind IN ('pagar','receber')),
            category_id BIGINT NOT NULL, default_account_id BIGINT, contact_id BIGINT, legal_case_id BIGINT,
            description TEXT NOT NULL CHECK (length(description) <= 140), document_number VARCHAR(40),
            issued_on DATE NOT NULL, due_on DATE NOT NULL, competence_month DATE NOT NULL CHECK (extract(day from competence_month)=1),
            amount_cents BIGINT NOT NULL CHECK (amount_cents > 0), status TEXT NOT NULL DEFAULT 'aberto'
                CHECK (status IN ('aberto','parcial','quitado','cancelado')),
            installment_group_id UUID, installment_index SMALLINT, installment_total SMALLINT,
            cancellation_reason VARCHAR(160), created_by BIGINT NOT NULL REFERENCES users(id),
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(), UNIQUE(firm_id,id),
            FOREIGN KEY(firm_id,category_id) REFERENCES finance_categories(firm_id,id),
            FOREIGN KEY(firm_id,default_account_id) REFERENCES finance_accounts(firm_id,id),
            FOREIGN KEY(firm_id,contact_id) REFERENCES contacts(firm_id,id),
            FOREIGN KEY(firm_id,legal_case_id) REFERENCES legal_cases(firm_id,id),
            CHECK ((installment_group_id IS NULL AND installment_index IS NULL AND installment_total IS NULL) OR
                (installment_group_id IS NOT NULL AND installment_index BETWEEN 1 AND installment_total AND installment_total BETWEEN 2 AND 60))
        )",
        "CREATE INDEX finance_titles_firm_due ON finance_titles(firm_id,kind,due_on,status)",
        "CREATE TABLE finance_title_settlements (
            id BIGSERIAL PRIMARY KEY, firm_id BIGINT NOT NULL, title_id BIGINT NOT NULL, entry_id BIGINT NOT NULL,
            amount_cents BIGINT NOT NULL CHECK(amount_cents > 0), extra_cents BIGINT NOT NULL DEFAULT 0 CHECK(extra_cents >= 0),
            discount_cents BIGINT NOT NULL DEFAULT 0 CHECK(discount_cents >= 0), paid_on DATE NOT NULL,
            reversed_by_entry_id BIGINT,
            FOREIGN KEY(firm_id,title_id) REFERENCES finance_titles(firm_id,id),
            FOREIGN KEY(firm_id,entry_id) REFERENCES finance_entries(firm_id,id),
            FOREIGN KEY(firm_id,reversed_by_entry_id) REFERENCES finance_entries(firm_id,id), UNIQUE(firm_id,id)
        )",
        "CREATE TABLE finance_title_links (
            firm_id BIGINT NOT NULL, title_id BIGINT NOT NULL, contact_id BIGINT, legal_case_id BIGINT,
            PRIMARY KEY(firm_id,title_id), FOREIGN KEY(firm_id,title_id) REFERENCES finance_titles(firm_id,id) ON DELETE CASCADE,
            FOREIGN KEY(firm_id,contact_id) REFERENCES contacts(firm_id,id), FOREIGN KEY(firm_id,legal_case_id) REFERENCES legal_cases(firm_id,id)
        )",
        "CREATE FUNCTION finance_title_guard() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN
                IF TG_OP = 'DELETE' THEN RAISE EXCEPTION 'finance titles are retained'; END IF;
                IF (NEW.amount_cents,NEW.kind,NEW.firm_id) IS DISTINCT FROM (OLD.amount_cents,OLD.kind,OLD.firm_id)
                   AND EXISTS(SELECT 1 FROM finance_title_settlements WHERE firm_id=OLD.firm_id AND title_id=OLD.id) THEN
                    RAISE EXCEPTION 'settled title fields are immutable';
                END IF;
                RETURN NEW;
            END $$",
        "CREATE TRIGGER finance_title_guard BEFORE UPDATE OR DELETE ON finance_titles FOR EACH ROW EXECUTE FUNCTION finance_title_guard()",
    ] { tx.execute(sql).await?; }
    Ok(())
}
