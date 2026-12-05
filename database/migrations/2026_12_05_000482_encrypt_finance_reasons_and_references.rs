use laravel::{crypt, db::AnyTransaction};

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    for sql in [
        "ALTER TABLE finance_titles ADD COLUMN cancellation_reason_encrypted TEXT",
        "ALTER TABLE finance_entries ADD COLUMN reversal_reason_encrypted TEXT",
        "ALTER TABLE invoices ADD COLUMN cancellation_reason_encrypted TEXT",
        "ALTER TABLE fee_retention_authorizations ADD COLUMN document_reference_encrypted TEXT",
        "ALTER TABLE client_fund_statements ADD COLUMN proof_reference_encrypted TEXT",
        "ALTER TABLE finance_titles DISABLE TRIGGER USER",
        "ALTER TABLE finance_entries DISABLE TRIGGER USER",
        "ALTER TABLE invoices DISABLE TRIGGER USER",
        "ALTER TABLE fee_retention_authorizations DISABLE TRIGGER USER",
        "ALTER TABLE client_fund_statements DISABLE TRIGGER USER",
        r#"DO $$
            DECLARE constraint_row RECORD;
            BEGIN
                FOR constraint_row IN
                    SELECT conrelid::regclass AS table_name, conname
                    FROM pg_constraint
                    WHERE contype='c' AND (
                        (conrelid='finance_titles'::regclass AND pg_get_constraintdef(oid) ~ '(^|[^[:alnum:]_])cancellation_reason([^[:alnum:]_]|$)') OR
                        (conrelid='finance_entries'::regclass AND pg_get_constraintdef(oid) ~ '(^|[^[:alnum:]_])reversal_reason([^[:alnum:]_]|$)') OR
                        (conrelid='invoices'::regclass AND pg_get_constraintdef(oid) ~ '(^|[^[:alnum:]_])cancellation_reason([^[:alnum:]_]|$)') OR
                        (conrelid='fee_retention_authorizations'::regclass AND pg_get_constraintdef(oid) ~ '(^|[^[:alnum:]_])document_reference([^[:alnum:]_]|$)') OR
                        (conrelid='client_fund_statements'::regclass AND pg_get_constraintdef(oid) ~ '(^|[^[:alnum:]_])proof_reference([^[:alnum:]_]|$)')
                    )
                LOOP
                    EXECUTE format('ALTER TABLE %s DROP CONSTRAINT %I', constraint_row.table_name, constraint_row.conname);
                END LOOP;
            END $$"#,
        "ALTER TABLE fee_retention_authorizations ALTER COLUMN document_reference DROP NOT NULL",
        "ALTER TABLE client_fund_statements ALTER COLUMN proof_reference DROP NOT NULL",
    ] {
        tx.query(sql).statement().await?;
    }

    let rows = tx.query("SELECT id,firm_id,cancellation_reason FROM finance_titles WHERE cancellation_reason IS NOT NULL ORDER BY id")
        .select_as::<(i64, i64, String)>().await?;
    for (id, firm_id, reason) in rows {
        tx.query("UPDATE finance_titles SET cancellation_reason_encrypted=$1,cancellation_reason=NULL WHERE firm_id=$2 AND id=$3")
            .bind(crypt::encrypt_string(&reason)?).bind(firm_id).bind(id).update().await?;
    }
    let rows = tx
        .query("SELECT id,firm_id,reversal_reason FROM finance_entries WHERE reversal_reason IS NOT NULL ORDER BY id")
        .select_as::<(i64, i64, String)>()
        .await?;
    for (id, firm_id, reason) in rows {
        tx.query(
            "UPDATE finance_entries SET reversal_reason_encrypted=$1,reversal_reason=NULL WHERE firm_id=$2 AND id=$3",
        )
        .bind(crypt::encrypt_string(&reason)?)
        .bind(firm_id)
        .bind(id)
        .update()
        .await?;
    }
    let rows = tx
        .query("SELECT id,firm_id,cancellation_reason FROM invoices WHERE cancellation_reason IS NOT NULL ORDER BY id")
        .select_as::<(i64, i64, String)>()
        .await?;
    for (id, firm_id, reason) in rows {
        tx.query(
            "UPDATE invoices SET cancellation_reason_encrypted=$1,cancellation_reason=NULL WHERE firm_id=$2 AND id=$3",
        )
        .bind(crypt::encrypt_string(&reason)?)
        .bind(firm_id)
        .bind(id)
        .update()
        .await?;
    }
    let rows = tx
        .query("SELECT id,firm_id,document_reference FROM fee_retention_authorizations ORDER BY id")
        .select_as::<(i64, i64, String)>()
        .await?;
    for (id, firm_id, reference) in rows {
        tx.query("UPDATE fee_retention_authorizations SET document_reference_encrypted=$1,document_reference=NULL WHERE firm_id=$2 AND id=$3")
            .bind(crypt::encrypt_string(&reference)?).bind(firm_id).bind(id).update().await?;
    }
    let rows = tx
        .query("SELECT id,firm_id,proof_reference FROM client_fund_statements ORDER BY id")
        .select_as::<(i64, i64, String)>()
        .await?;
    for (id, firm_id, reference) in rows {
        tx.query("UPDATE client_fund_statements SET proof_reference_encrypted=$1,proof_reference=NULL WHERE firm_id=$2 AND id=$3")
            .bind(crypt::encrypt_string(&reference)?).bind(firm_id).bind(id).update().await?;
    }

    for sql in [
        "ALTER TABLE finance_titles DROP COLUMN cancellation_reason",
        "ALTER TABLE finance_entries DROP COLUMN reversal_reason",
        "ALTER TABLE invoices DROP COLUMN cancellation_reason",
        "ALTER TABLE fee_retention_authorizations DROP COLUMN document_reference",
        "ALTER TABLE client_fund_statements DROP COLUMN proof_reference",
        "ALTER TABLE finance_titles ADD CONSTRAINT finance_titles_cancellation_reason_encrypted_check CHECK ((status='cancelado')=(cancellation_reason_encrypted IS NOT NULL))",
        "ALTER TABLE finance_entries ADD CONSTRAINT finance_entries_reversal_reason_encrypted_check CHECK ((reverses_entry_id IS NULL)=(reversal_reason_encrypted IS NULL))",
        "ALTER TABLE invoices ADD CONSTRAINT invoices_cancellation_reason_encrypted_check CHECK ((status='cancelada')=(cancellation_reason_encrypted IS NOT NULL))",
        "ALTER TABLE fee_retention_authorizations ALTER COLUMN document_reference_encrypted SET NOT NULL",
        "ALTER TABLE client_fund_statements ALTER COLUMN proof_reference_encrypted SET NOT NULL",
    ] {
        tx.query(sql).statement().await?;
    }

    for sql in [
        r#"CREATE OR REPLACE FUNCTION guard_finance_entry() RETURNS trigger LANGUAGE plpgsql AS $$
            DECLARE entry_nature TEXT; firm_form TEXT; account_active BOOLEAN; category_active BOOLEAN;
                    original finance_entries%ROWTYPE;
            BEGIN
                IF TG_OP = 'UPDATE' THEN
                    IF current_setting('actaz.finance_description_rotation', true) = 'on'
                       AND (NEW.description IS DISTINCT FROM OLD.description
                            OR NEW.reversal_reason_encrypted IS DISTINCT FROM OLD.reversal_reason_encrypted)
                       AND (to_jsonb(NEW) - 'description' - 'reversal_reason_encrypted') =
                           (to_jsonb(OLD) - 'description' - 'reversal_reason_encrypted') THEN
                        RETURN NEW;
                    END IF;
                    RAISE EXCEPTION 'financial entries are append-only; post a reversal';
                ELSIF TG_OP = 'DELETE' THEN
                    RAISE EXCEPTION 'financial entries are append-only; post a reversal';
                ELSIF TG_OP = 'TRUNCATE' THEN
                    RAISE EXCEPTION 'financial entries are append-only; post a reversal';
                END IF;
                SELECT legal_form INTO firm_form FROM firms WHERE id = NEW.firm_id FOR SHARE;
                SELECT nature, active INTO entry_nature, category_active FROM finance_categories
                    WHERE firm_id = NEW.firm_id AND id = NEW.category_id FOR SHARE;
                SELECT active INTO account_active FROM finance_accounts
                    WHERE firm_id = NEW.firm_id AND id = NEW.account_id FOR SHARE;
                IF firm_form IS NULL OR entry_nature IS NULL OR account_active IS NULL OR category_active IS NULL
                   OR (NEW.reverses_entry_id IS NULL AND
                       (account_active IS DISTINCT FROM TRUE OR category_active IS DISTINCT FROM TRUE)) THEN
                    RAISE EXCEPTION 'finance entry requires same-firm settings, category and an active account';
                END IF;
                IF (entry_nature = 'transferencia') <> (NEW.transfer_group_id IS NOT NULL) THEN
                    RAISE EXCEPTION 'transfer entries require the reserved transfer group';
                END IF;
                IF entry_nature = 'despesa_pessoal' AND firm_form <> 'autonomo_pf' AND NEW.reverses_entry_id IS NULL THEN
                    RAISE EXCEPTION 'Despesa pessoal não pode ser lançada nos livros da sociedade. Registre pró-labore, distribuição de lucros ou adiantamento de distribuição.';
                END IF;
                IF NEW.reverses_entry_id IS NOT NULL THEN
                    SELECT * INTO original FROM finance_entries
                    WHERE firm_id = NEW.firm_id AND id = NEW.reverses_entry_id FOR SHARE;
                    IF NOT FOUND OR original.amount_cents <> NEW.amount_cents
                       OR original.direction = NEW.direction OR original.account_id <> NEW.account_id
                       OR original.category_id <> NEW.category_id THEN
                        RAISE EXCEPTION 'reversal must keep original category, account and amount with opposite direction';
                    END IF;
                    IF entry_nature = 'despesa_pessoal' AND firm_form <> 'autonomo_pf'
                       AND (SELECT c.nature FROM finance_categories c
                            WHERE c.firm_id = original.firm_id AND c.id = original.category_id) <> 'despesa_pessoal' THEN
                        RAISE EXCEPTION 'society personal expense reversal is allowed only for a historical PF expense';
                    END IF;
                    IF EXISTS (SELECT 1 FROM finance_entries WHERE firm_id = NEW.firm_id AND reverses_entry_id = original.id) THEN
                        RAISE EXCEPTION 'entry already reversed';
                    END IF;
                END IF;
                RETURN NEW;
            END;
        $$"#,
        r#"CREATE OR REPLACE FUNCTION finance_title_guard() RETURNS trigger LANGUAGE plpgsql AS $$
            DECLARE nature TEXT; category_code TEXT; expected_nature TEXT; category_active BOOLEAN; account_active BOOLEAN;
            BEGIN
                IF TG_OP = 'DELETE' THEN RAISE EXCEPTION 'finance titles are retained'; END IF;
                IF TG_OP = 'INSERT' AND NEW.status IS DISTINCT FROM 'aberto' THEN
                    RAISE EXCEPTION 'new finance titles must start open';
                END IF;
                IF TG_OP = 'UPDATE' AND current_setting('actaz.finance_title_description_rotation', true) = 'on'
                   AND (NEW.description IS DISTINCT FROM OLD.description
                        OR NEW.cancellation_reason_encrypted IS DISTINCT FROM OLD.cancellation_reason_encrypted)
                   AND (to_jsonb(NEW) - 'description' - 'cancellation_reason_encrypted') =
                       (to_jsonb(OLD) - 'description' - 'cancellation_reason_encrypted') THEN
                    RETURN NEW;
                END IF;
                IF TG_OP = 'UPDATE' AND (NEW.amount_cents, NEW.kind, NEW.firm_id, NEW.category_id)
                   IS DISTINCT FROM (OLD.amount_cents, OLD.kind, OLD.firm_id, OLD.category_id)
                   AND EXISTS (SELECT 1 FROM finance_title_settlements WHERE firm_id = OLD.firm_id AND title_id = OLD.id) THEN
                    RAISE EXCEPTION 'settled title fields are immutable';
                END IF;
                IF TG_OP = 'INSERT' THEN
                    SELECT c.nature,c.code,c.active INTO nature,category_code,category_active FROM finance_categories c
                        WHERE c.firm_id=NEW.firm_id AND c.id=NEW.category_id;
                    expected_nature:=CASE WHEN category_code IN ('sucumbencia_devida_advogado','sucumbencia_pendente_rateio') THEN 'passivo_terceiros'
                        ELSE CASE NEW.kind WHEN 'pagar' THEN 'despesa' WHEN 'receber' THEN 'receita' ELSE '' END END;
                    IF NOT FOUND OR category_active IS DISTINCT FROM TRUE OR nature<>expected_nature THEN RAISE EXCEPTION 'finance title requires an active compatible category'; END IF;
                    IF NEW.default_account_id IS NOT NULL THEN
                        SELECT active INTO account_active FROM finance_accounts WHERE firm_id=NEW.firm_id AND id=NEW.default_account_id;
                        IF account_active IS DISTINCT FROM TRUE THEN RAISE EXCEPTION 'default account must be active'; END IF;
                    END IF;
                END IF;
                IF TG_OP='UPDATE' AND (NEW.kind IS DISTINCT FROM OLD.kind OR NEW.category_id IS DISTINCT FROM OLD.category_id) THEN
                    SELECT c.nature,c.code,c.active INTO nature,category_code,category_active FROM finance_categories c
                        WHERE c.firm_id=NEW.firm_id AND c.id=NEW.category_id;
                    expected_nature:=CASE WHEN category_code IN ('sucumbencia_devida_advogado','sucumbencia_pendente_rateio')
                        THEN 'passivo_terceiros' ELSE CASE NEW.kind WHEN 'pagar' THEN 'despesa' WHEN 'receber' THEN 'receita' ELSE '' END END;
                    IF NOT FOUND OR category_active IS DISTINCT FROM TRUE OR nature<>expected_nature THEN
                        RAISE EXCEPTION 'finance title requires an active compatible category';
                    END IF;
                END IF;
                IF TG_OP='UPDATE' AND NEW.status IS DISTINCT FROM OLD.status
                   AND COALESCE(current_setting('actaz.finance_title_status',true),'') <> 'on' AND NEW.status <> 'cancelado'
                THEN RAISE EXCEPTION 'title status is derived from settlements'; END IF;
                IF NEW.status='cancelado' AND OLD.status IS DISTINCT FROM 'cancelado' THEN
                    IF EXISTS (SELECT 1 FROM invoices i WHERE i.firm_id=OLD.firm_id AND (i.receivable_title_id=OLD.id OR i.expense_receivable_title_id=OLD.id) AND i.status<>'cancelada')
                       AND COALESCE(current_setting('actaz.invoice_cancel',true),'') <> 'on'
                    THEN RAISE EXCEPTION 'cancele pela fatura'; END IF;
                    IF EXISTS (SELECT 1 FROM finance_title_settlements WHERE firm_id=OLD.firm_id AND title_id=OLD.id AND reversed_by_entry_id IS NULL)
                    THEN RAISE EXCEPTION 'titles with active settlements cannot be cancelled'; END IF;
                END IF;
                RETURN NEW;
            END; $$"#,
        r#"CREATE OR REPLACE FUNCTION guard_invoice() RETURNS trigger LANGUAGE plpgsql AS $$
            DECLARE old_has_nsfe BOOLEAN;
            BEGIN
                IF TG_OP='DELETE' THEN
                    IF OLD.status='rascunho' AND COALESCE(current_setting('actaz.invoice_draft_delete',true),'')='on' THEN RETURN OLD; END IF;
                    RAISE EXCEPTION 'invoices are retained';
                END IF;
                IF TG_OP='UPDATE' AND OLD.status='rascunho' AND NEW.status='rascunho' THEN RETURN NEW; END IF;
                IF TG_OP='UPDATE' AND OLD.status IN ('emitida','cancelada')
                   AND COALESCE(current_setting('actaz.invoice_key_rotation',true),'')='on'
                   AND (NEW.service_description IS DISTINCT FROM OLD.service_description
                     OR NEW.free_text_encrypted IS DISTINCT FROM OLD.free_text_encrypted
                     OR NEW.nsfe_xml_encrypted IS DISTINCT FROM OLD.nsfe_xml_encrypted
                     OR NEW.cancellation_reason_encrypted IS DISTINCT FROM OLD.cancellation_reason_encrypted)
                   AND ROW(NEW.id,NEW.firm_id,NEW.client_contact_id,NEW.status,NEW.invoice_number,NEW.issued_on,NEW.due_on,NEW.competence_month,
                       NEW.public_body_payer,NEW.gross_cents,NEW.expense_cents,NEW.irrf_cents,NEW.csrf_cents,NEW.iss_cents,NEW.net_cents,NEW.csrf_cumulative_cents,
                       NEW.nsfe_number,NEW.nsfe_issued_on,NEW.receivable_title_id,NEW.expense_receivable_title_id,NEW.cancellation_txid,NEW.created_by,NEW.created_at)
                     IS NOT DISTINCT FROM ROW(OLD.id,OLD.firm_id,OLD.client_contact_id,OLD.status,OLD.invoice_number,OLD.issued_on,OLD.due_on,OLD.competence_month,
                       OLD.public_body_payer,OLD.gross_cents,OLD.expense_cents,OLD.irrf_cents,OLD.csrf_cents,OLD.iss_cents,OLD.net_cents,OLD.csrf_cumulative_cents,
                       OLD.nsfe_number,OLD.nsfe_issued_on,OLD.receivable_title_id,OLD.expense_receivable_title_id,OLD.cancellation_txid,OLD.created_by,OLD.created_at)
                THEN RETURN NEW; END IF;
                IF TG_OP='UPDATE' AND OLD.status='rascunho' AND NEW.status='emitida' THEN
                    IF COALESCE(current_setting('actaz.invoice_emit',true),'')<>'on' THEN RAISE EXCEPTION 'invoice emission requires the invoicing service transaction'; END IF;
                    IF ROW(NEW.id,NEW.firm_id,NEW.client_contact_id,NEW.competence_month,NEW.created_by,NEW.created_at)
                       IS DISTINCT FROM ROW(OLD.id,OLD.firm_id,OLD.client_contact_id,OLD.competence_month,OLD.created_by,OLD.created_at)
                    THEN RAISE EXCEPTION 'invoice identity is immutable'; END IF;
                    IF NEW.receivable_title_id IS NULL AND NEW.gross_cents-NEW.irrf_cents-NEW.csrf_cents-NEW.iss_cents<>0 THEN
                        RAISE EXCEPTION 'invoice fee subtotal requires its linked fee receivable title';
                    END IF;
                    IF NEW.expense_receivable_title_id IS NULL AND NEW.expense_cents<>0 THEN
                        RAISE EXCEPTION 'invoice expense subtotal requires its linked reimbursement title';
                    END IF;
                    IF NEW.receivable_title_id IS NULL AND NEW.expense_receivable_title_id IS NULL THEN RAISE EXCEPTION 'invoice requires a receivable title'; END IF;
                    IF NEW.net_cents<>NEW.gross_cents+NEW.expense_cents-NEW.irrf_cents-NEW.csrf_cents-NEW.iss_cents THEN
                        RAISE EXCEPTION 'invoice net amount does not match its subtotals';
                    END IF;
                    IF EXISTS (SELECT 1 FROM invoice_items WHERE firm_id=NEW.firm_id AND invoice_id=NEW.id AND kind='tempo'
                       AND (minutes_snapshot IS NULL OR worked_on_snapshot IS NULL OR rate_cents_snapshot IS NULL OR band_code_snapshot IS NULL))
                    THEN RAISE EXCEPTION 'time invoice items require immutable issue snapshots'; END IF;
                    RETURN NEW;
                END IF;
                IF TG_OP='UPDATE' AND OLD.status IN ('emitida','cancelada') AND NEW.status=OLD.status
                   AND ROW(NEW.nsfe_number,NEW.nsfe_issued_on,NEW.nsfe_xml_encrypted) IS DISTINCT FROM ROW(OLD.nsfe_number,OLD.nsfe_issued_on,OLD.nsfe_xml_encrypted) THEN
                    old_has_nsfe:=OLD.nsfe_number IS NOT NULL OR OLD.nsfe_issued_on IS NOT NULL OR OLD.nsfe_xml_encrypted IS NOT NULL;
                    IF old_has_nsfe OR (NEW.nsfe_number IS NULL)<>(NEW.nsfe_issued_on IS NULL)
                       OR ROW(NEW.id,NEW.firm_id,NEW.client_contact_id,NEW.status,NEW.invoice_number,NEW.issued_on,NEW.due_on,NEW.competence_month,
                        NEW.service_description,NEW.free_text_encrypted,NEW.public_body_payer,NEW.gross_cents,NEW.expense_cents,NEW.irrf_cents,NEW.csrf_cents,NEW.iss_cents,
                        NEW.net_cents,NEW.csrf_cumulative_cents,NEW.cancellation_reason_encrypted,NEW.receivable_title_id,NEW.expense_receivable_title_id,NEW.cancellation_txid,NEW.created_by,NEW.created_at)
                       IS DISTINCT FROM ROW(OLD.id,OLD.firm_id,OLD.client_contact_id,OLD.status,OLD.invoice_number,OLD.issued_on,OLD.due_on,OLD.competence_month,
                        OLD.service_description,OLD.free_text_encrypted,OLD.public_body_payer,OLD.gross_cents,OLD.expense_cents,OLD.irrf_cents,OLD.csrf_cents,OLD.iss_cents,
                        OLD.net_cents,OLD.csrf_cumulative_cents,OLD.cancellation_reason_encrypted,OLD.receivable_title_id,OLD.expense_receivable_title_id,OLD.cancellation_txid,OLD.created_by,OLD.created_at)
                    THEN RAISE EXCEPTION 'NFS-e data is immutable after it is first recorded'; END IF;
                    RETURN NEW;
                END IF;
                IF TG_OP='UPDATE' AND OLD.status='emitida' AND NEW.status='cancelada'
                   AND COALESCE(current_setting('actaz.invoice_cancel',true),'')='on'
                   AND ROW(NEW.id,NEW.firm_id,NEW.client_contact_id,NEW.invoice_number,NEW.issued_on,NEW.due_on,NEW.competence_month,
                       NEW.service_description,NEW.free_text_encrypted,NEW.public_body_payer,NEW.gross_cents,NEW.expense_cents,NEW.irrf_cents,NEW.csrf_cents,NEW.iss_cents,
                       NEW.net_cents,NEW.csrf_cumulative_cents,NEW.nsfe_number,NEW.nsfe_issued_on,NEW.nsfe_xml_encrypted,NEW.receivable_title_id,
                       NEW.expense_receivable_title_id,NEW.created_by,NEW.created_at)
                     IS NOT DISTINCT FROM ROW(OLD.id,OLD.firm_id,OLD.client_contact_id,OLD.invoice_number,OLD.issued_on,OLD.due_on,OLD.competence_month,
                       OLD.service_description,OLD.free_text_encrypted,OLD.public_body_payer,OLD.gross_cents,OLD.expense_cents,OLD.irrf_cents,OLD.csrf_cents,OLD.iss_cents,
                       OLD.net_cents,OLD.csrf_cumulative_cents,OLD.nsfe_number,OLD.nsfe_issued_on,OLD.nsfe_xml_encrypted,OLD.receivable_title_id,
                       OLD.expense_receivable_title_id,OLD.created_by,OLD.created_at)
                THEN
                    NEW.cancellation_txid:=txid_current();
                    IF NEW.cancellation_reason_encrypted IS NULL THEN RAISE EXCEPTION 'cancellation reason is required'; END IF;
                    IF EXISTS (SELECT 1 FROM finance_title_settlements WHERE firm_id=OLD.firm_id AND title_id IN (OLD.receivable_title_id,OLD.expense_receivable_title_id) AND reversed_by_entry_id IS NULL)
                       OR (OLD.receivable_title_id IS NOT NULL AND NOT EXISTS (SELECT 1 FROM finance_titles WHERE firm_id=OLD.firm_id AND id=OLD.receivable_title_id AND status='cancelado' AND cancellation_reason_encrypted=NEW.cancellation_reason_encrypted))
                       OR (OLD.expense_receivable_title_id IS NOT NULL AND NOT EXISTS (SELECT 1 FROM finance_titles WHERE firm_id=OLD.firm_id AND id=OLD.expense_receivable_title_id AND status='cancelado' AND cancellation_reason_encrypted=NEW.cancellation_reason_encrypted))
                    THEN RAISE EXCEPTION 'invoice cancellation requires its unsettled receivable titles to be cancelled'; END IF;
                    RETURN NEW;
                END IF;
                RAISE EXCEPTION 'invoice state is immutable';
            END; $$"#,
        r#"CREATE OR REPLACE FUNCTION guard_client_fund_immutable() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN
                IF TG_OP='UPDATE' AND current_setting('actaz.client_fund_key_rotation',true)='on' AND
                   ((TG_TABLE_NAME='client_fund_receipts' AND (to_jsonb(NEW)->'description_encrypted') IS DISTINCT FROM (to_jsonb(OLD)->'description_encrypted') AND
                     (to_jsonb(NEW)-'description_encrypted')=(to_jsonb(OLD)-'description_encrypted')) OR
                    (TG_TABLE_NAME='client_fund_statements' AND ((to_jsonb(NEW)->'tax_description_encrypted') IS DISTINCT FROM (to_jsonb(OLD)->'tax_description_encrypted') OR
                     (to_jsonb(NEW)->'proof_reference_encrypted') IS DISTINCT FROM (to_jsonb(OLD)->'proof_reference_encrypted')) AND
                     (to_jsonb(NEW)-'tax_description_encrypted'-'proof_reference_encrypted')=(to_jsonb(OLD)-'tax_description_encrypted'-'proof_reference_encrypted')) OR
                    (TG_TABLE_NAME IN ('client_fund_statement_reversals','client_fund_receipt_reversals') AND
                     (to_jsonb(NEW)->'reason_encrypted') IS DISTINCT FROM (to_jsonb(OLD)->'reason_encrypted') AND
                     (to_jsonb(NEW)-'reason_encrypted')=(to_jsonb(OLD)-'reason_encrypted'))) THEN RETURN NEW; END IF;
                IF TG_OP='UPDATE' AND current_setting('actaz.crm_merge',true)='on' AND
                   (to_jsonb(NEW)->'contact_id') IS DISTINCT FROM (to_jsonb(OLD)->'contact_id') AND
                   ((TG_TABLE_NAME='client_fund_receipts' AND (to_jsonb(NEW)-'contact_id')=(to_jsonb(OLD)-'contact_id')) OR
                    (TG_TABLE_NAME='client_fund_statements' AND (to_jsonb(NEW)-'contact_id')=(to_jsonb(OLD)-'contact_id'))) THEN RETURN NEW; END IF;
                RAISE EXCEPTION 'client fund financial records are immutable';
            END $$"#,
    ] {
        tx.query(sql).statement().await?;
    }

    for sql in [
        "ALTER TABLE finance_titles ENABLE TRIGGER USER",
        "ALTER TABLE finance_entries ENABLE TRIGGER USER",
        "ALTER TABLE invoices ENABLE TRIGGER USER",
        "ALTER TABLE fee_retention_authorizations ENABLE TRIGGER USER",
        "ALTER TABLE client_fund_statements ENABLE TRIGGER USER",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}
