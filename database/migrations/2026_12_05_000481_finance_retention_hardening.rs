use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    for sql in [
        "CREATE OR REPLACE FUNCTION finance_document_retention_until(p_firm_id BIGINT, p_contact_id BIGINT, p_additional_date DATE DEFAULT NULL)
         RETURNS DATE LANGUAGE plpgsql STABLE AS $$
         DECLARE last_activity DATE; mandate_end DATE; financial_until DATE; mandate_until DATE;
         BEGIN
             SELECT max(activity_on) INTO last_activity FROM (
                 SELECT i.issued_on AS activity_on FROM invoices i WHERE i.firm_id=p_firm_id AND i.client_contact_id=p_contact_id AND i.issued_on IS NOT NULL
                 UNION ALL SELECT s.paid_on FROM finance_title_settlements s JOIN finance_title_links l ON l.firm_id=s.firm_id AND l.title_id=s.title_id WHERE s.firm_id=p_firm_id AND l.contact_id=p_contact_id
                 UNION ALL SELECT e.occurred_on FROM finance_entries e JOIN finance_entry_links l ON l.firm_id=e.firm_id AND l.entry_id=e.id WHERE e.firm_id=p_firm_id AND l.contact_id=p_contact_id
                 UNION ALL SELECT r.cleared_on FROM client_fund_receipts r WHERE r.firm_id=p_firm_id AND r.contact_id=p_contact_id
                 UNION ALL SELECT s.transferred_on FROM client_fund_statements s WHERE s.firm_id=p_firm_id AND s.contact_id=p_contact_id
                 UNION ALL SELECT sr.reversed_on FROM client_fund_statement_reversals sr JOIN client_fund_statements s ON s.firm_id=sr.firm_id AND s.id=sr.statement_id WHERE s.firm_id=p_firm_id AND s.contact_id=p_contact_id
                 UNION ALL SELECT rr.reversed_on FROM client_fund_receipt_reversals rr JOIN client_fund_receipts r ON r.firm_id=rr.firm_id AND r.id=rr.receipt_id WHERE r.firm_id=p_firm_id AND r.contact_id=p_contact_id
                 UNION ALL SELECT ce.paid_on FROM case_expenses ce JOIN legal_cases lc ON lc.firm_id=ce.firm_id AND lc.id=ce.legal_case_id WHERE ce.firm_id=p_firm_id AND lc.contact_id=p_contact_id AND ce.paid_on IS NOT NULL
                 UNION ALL SELECT o.received_on FROM case_expense_opponent_reimbursements o JOIN case_expenses ce ON ce.firm_id=o.firm_id AND ce.id=o.expense_id JOIN legal_cases lc ON lc.firm_id=ce.firm_id AND lc.id=ce.legal_case_id WHERE o.firm_id=p_firm_id AND lc.contact_id=p_contact_id
                 UNION ALL SELECT (r.created_at AT TIME ZONE 'America/Sao_Paulo')::date FROM case_expense_receipts r JOIN case_expenses ce ON ce.firm_id=r.firm_id AND ce.id=r.expense_id JOIN legal_cases lc ON lc.firm_id=ce.firm_id AND lc.id=ce.legal_case_id WHERE r.firm_id=p_firm_id AND lc.contact_id=p_contact_id
             ) activity;
             SELECT contract_mandate_ended_on INTO mandate_end FROM contacts WHERE firm_id=p_firm_id AND id=p_contact_id;
             last_activity := GREATEST(last_activity,p_additional_date);
             IF last_activity IS NOT NULL THEN financial_until := make_date(EXTRACT(YEAR FROM last_activity)::INTEGER + 6,1,1); END IF;
             IF mandate_end IS NOT NULL THEN mandate_until := (mandate_end + INTERVAL '5 years')::date; END IF;
             RETURN GREATEST(financial_until,mandate_until);
         END; $$",
        "CREATE OR REPLACE FUNCTION case_expense_receipts_guard() RETURNS trigger LANGUAGE plpgsql AS $$
         DECLARE current_status TEXT; paid_on_value DATE; retention_until DATE; contact BIGINT; receipt_anchor DATE;
         BEGIN
             IF TG_OP='DELETE' THEN
                 SELECT e.status,e.paid_on,lc.contact_id INTO current_status,paid_on_value,contact
                   FROM case_expenses e JOIN legal_cases lc ON lc.firm_id=e.firm_id AND lc.id=e.legal_case_id
                   WHERE e.firm_id=OLD.firm_id AND e.id=OLD.expense_id;
                 SELECT GREATEST((OLD.created_at AT TIME ZONE 'America/Sao_Paulo')::date,
                     paid_on_value,(SELECT max(received_on) FROM case_expense_opponent_reimbursements WHERE firm_id=OLD.firm_id AND expense_id=OLD.expense_id),
                     (SELECT max(s.paid_on) FROM case_expense_settlement_allocations a JOIN finance_title_settlements s ON s.firm_id=a.firm_id AND s.id=a.settlement_id WHERE a.firm_id=OLD.firm_id AND a.expense_id=OLD.expense_id),
                     (SELECT max(i.issued_on) FROM case_expenses e JOIN invoices i ON i.firm_id=e.firm_id AND i.id=e.invoice_id WHERE e.firm_id=OLD.firm_id AND e.id=OLD.expense_id)) INTO receipt_anchor;
                 retention_until := finance_document_retention_until(OLD.firm_id,contact,receipt_anchor);
                 IF (SELECT finance_tax_proceeding_open FROM firms WHERE id=OLD.firm_id FOR SHARE) IS TRUE
                    OR retention_until IS NULL OR (now() AT TIME ZONE 'America/Sao_Paulo')::date < retention_until THEN
                     RAISE EXCEPTION 'receipt is protected by its retention period';
                 END IF;
                 RETURN OLD;
             END IF;
             IF current_setting('actaz.case_expense_key_rotation', true) = 'on'
                AND (to_jsonb(NEW) - 'original_name_encrypted' - 'data_key_encrypted') =
                    (to_jsonb(OLD) - 'original_name_encrypted' - 'data_key_encrypted') THEN RETURN NEW; END IF;
             RAISE EXCEPTION 'expense receipt metadata is immutable';
         END; $$",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}
