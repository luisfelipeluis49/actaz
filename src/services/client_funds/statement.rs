use super::*;

pub async fn create_statement(firm_id: i64, input: NewStatement<'_>) -> laravel::Result<i64> {
    create_statement_with_basis(firm_id, input, None, &[], false).await
}

pub async fn create_statement_with_fee_titles(
    firm_id: i64,
    input: NewStatement<'_>,
    fee_title_ids: &[i64],
) -> laravel::Result<i64> {
    create_statement_with_basis(firm_id, input, None, fee_title_ids, false).await
}

pub async fn create_statement_confirmed_free_standing(
    firm_id: i64,
    input: NewStatement<'_>,
    confirmed: bool,
) -> laravel::Result<i64> {
    create_statement_with_basis(firm_id, input, None, &[], confirmed).await
}

pub async fn create_statement_with_case_fee_agreement(
    firm_id: i64,
    agreement_id: i64,
    input: NewStatement<'_>,
) -> laravel::Result<i64> {
    create_statement_with_case_fee_agreement_and_titles(firm_id, agreement_id, input, &[], false).await
}

pub async fn create_statement_with_case_fee_agreement_and_titles(
    firm_id: i64,
    agreement_id: i64,
    input: NewStatement<'_>,
    fee_title_ids: &[i64],
    confirm_free_standing_fee_retention: bool,
) -> laravel::Result<i64> {
    let has_clause = case_fees::retention_clause(firm_id, agreement_id)
        .await?
        .is_some_and(|clause| !clause.trim().is_empty());
    if !has_clause {
        return Err(field_error(
            "case_fee_agreement_id",
            "O acordo não contém uma cláusula de retenção válida.",
        ));
    }
    create_statement_with_basis(
        firm_id,
        input,
        Some(agreement_id),
        fee_title_ids,
        confirm_free_standing_fee_retention,
    )
    .await
}

pub(super) async fn create_statement_with_basis(
    firm_id: i64,
    input: NewStatement<'_>,
    retention_agreement_id: Option<i64>,
    fee_title_ids: &[i64],
    confirm_free_standing_fee_retention: bool,
) -> laravel::Result<i64> {
    if input.authorization_id.is_some() && retention_agreement_id.is_some() {
        return Err(field_error(
            "authorization_id",
            "Escolha uma única base para a retenção de honorários.",
        ));
    }
    if input.receipt_ids.is_empty()
        || input.receipt_ids.len() > 250
        || input.fee_cents < 0
        || input.tax_cents < 0
        || input.proof_reference.trim().is_empty()
        || input.proof_reference.chars().count() > 120
        || input.transferred_on.parse::<Date>().is_err()
        || input
            .tax_description
            .is_some_and(|text| text.trim().is_empty() || text.chars().count() > 160)
    {
        return Err(field_error("statement", "Confira os dados da prestação de contas."));
    }
    let mut receipt_ids = input.receipt_ids.to_vec();
    receipt_ids.sort_unstable();
    receipt_ids.dedup();
    if receipt_ids.len() != input.receipt_ids.len() {
        return Err(field_error(
            "receipt_ids",
            "Não repita recibos na mesma prestação de contas.",
        ));
    }
    let mut expense_ids = input.expense_ids.to_vec();
    expense_ids.sort_unstable();
    expense_ids.dedup();
    if expense_ids.len() != input.expense_ids.len() {
        return Err(field_error(
            "expense_ids",
            "Não repita despesas na mesma prestação de contas.",
        ));
    }
    let fee_title_ids_len = fee_title_ids.len();
    let mut fee_title_ids = fee_title_ids.to_vec();
    fee_title_ids.sort_unstable();
    fee_title_ids.dedup();
    if fee_title_ids.len() != fee_title_ids_len {
        return Err(field_error("fee_title_ids", "Não repita títulos na retenção."));
    }
    let tax_description = input
        .tax_description
        .map(str::trim)
        .map(crypt::encrypt_string)
        .transpose()?;
    let proof_reference = crypt::encrypt_string(input.proof_reference.trim())?;
    db::transaction(async |tx| {
        lock_firm(tx,firm_id).await?;
        let mut receipts = Vec::new();
        for receipt_id in &receipt_ids {
            let row = tx.query("SELECT r.id,r.contact_id,r.legal_case_id,r.account_id,r.origin,r.cleared_on::text,
                (r.gross_cents-COALESCE((SELECT sum(i.gross_cents) FROM client_fund_statement_items i
                    JOIN client_fund_statements s ON s.firm_id=i.firm_id AND s.id=i.statement_id
                    WHERE i.firm_id=r.firm_id AND i.receipt_id=r.id
                      AND NOT EXISTS(SELECT 1 FROM client_fund_statement_reversals sr WHERE sr.firm_id=s.firm_id AND sr.statement_id=s.id)),0))::bigint AS remaining_cents
                FROM client_fund_receipts r WHERE r.firm_id=$1 AND r.id=$2 FOR UPDATE")
                .bind(firm_id).bind(receipt_id).select_one_as::<ReceiptSnapshot>().await?.ok_or_else(|| laravel::abort(404))?;
            if tx.query("SELECT EXISTS(SELECT 1 FROM client_fund_receipt_reversals WHERE firm_id=$1 AND receipt_id=$2)")
                .bind(firm_id).bind(receipt_id).scalar::<bool>().await?.unwrap_or(false) {
                return Err(field_error("receipt_ids", "Um recibo estornado não pode ser incluído em outra prestação."));
            }
            if row.remaining_cents <= 0 { return Err(field_error("receipt_ids", "Este recibo já foi totalmente repassado.")); }
            receipts.push(row);
        }
        let contact_id = receipts[0].contact_id;
        if receipts.iter().any(|r| r.contact_id != contact_id) { return Err(field_error("receipt_ids", "Selecione recibos de um único cliente.")); }
        if receipts.iter().any(|r| r.account_id != receipts[0].account_id)
            || input.holding_account_id != receipts[0].account_id
        {
            return Err(field_error("holding_account_id", "Os recibos devem pertencer à mesma conta que recebeu os depósitos."));
        }
        let mut expenses = Vec::new();
        for expense_id in &expense_ids {
            let row = tx.query("SELECT e.id,e.legal_case_id,l.title_id,
                case_expense_outstanding_cents(e.firm_id,e.id) AS amount_cents,
                date_trunc('month',e.incurred_on)::date::text AS competence_month,
                e.status,e.funding_state
                FROM case_expenses e JOIN legal_cases lc ON lc.firm_id=e.firm_id AND lc.id=e.legal_case_id
                LEFT JOIN case_expense_title_links l ON l.firm_id=e.firm_id AND l.expense_id=e.id AND l.active
                WHERE e.firm_id=$1 AND e.id=$2 AND lc.contact_id=$3 AND e.funding_state='adiantada_escritorio_pendente'
                  AND e.invoice_id IS NULL AND e.client_fund_statement_id IS NULL AND e.status IN ('registrada','em_reembolso') AND e.reimbursable
                  AND EXISTS(SELECT 1 FROM case_expense_receipts r WHERE r.firm_id=e.firm_id AND r.expense_id=e.id)
                FOR UPDATE OF e")
                .bind(firm_id).bind(expense_id).bind(contact_id).select_one_as::<ExpenseSnapshot>().await?.ok_or_else(|| laravel::abort(404))?;
            if row.amount_cents <= 0 {
                return Err(field_error("expense_ids", "Esta despesa já foi integralmente reembolsada."));
            }
            if let Some(title_id) = row.title_id {
                let linked = tx.query("SELECT expense_id FROM case_expense_title_links WHERE firm_id=$1 AND title_id=$2 AND active ORDER BY expense_id")
                    .bind(firm_id).bind(title_id).select_as::<(i64,)>().await?;
                if linked.iter().any(|row| !expense_ids.contains(&row.0)) {
                    return Err(field_error("expense_ids", "Selecione todas as despesas vinculadas ao mesmo título de reembolso."));
                }
            }
            expenses.push(row);
        }
        let gross_cents = receipts.iter().try_fold(0_i64, |total,r| total.checked_add(r.remaining_cents)).ok_or_else(|| field_error("receipt_ids", "O saldo excede o limite permitido."))?;
        let expenses_cents = expenses.iter().try_fold(0_i64, |total,e| total.checked_add(e.amount_cents)).ok_or_else(|| field_error("expense_ids", "O total excede o limite permitido."))?;
        let net_cents = gross_cents.checked_sub(input.fee_cents).and_then(|n| n.checked_sub(expenses_cents)).and_then(|n| n.checked_sub(input.tax_cents)).filter(|n| *n >= 0)
            .ok_or_else(|| field_error("net_cents", "O valor líquido não pode ser negativo."))?;
        let fee_titles = if input.fee_cents > 0 {
            let legal_case_id = receipts[0].legal_case_id;
            if receipts.iter().any(|receipt| receipt.legal_case_id != legal_case_id) {
                return Err(field_error("fee_title_ids", "A retenção de honorários exige recibos do mesmo processo."));
            }
            if fee_title_ids.is_empty() {
                let has_open_fee_title = tx.query("SELECT EXISTS(
                    SELECT 1 FROM finance_titles t JOIN finance_title_links l ON l.firm_id=t.firm_id AND l.title_id=t.id
                    WHERE t.firm_id=$1 AND l.contact_id=$2
                      AND (l.legal_case_id IS NOT DISTINCT FROM $3 OR (l.legal_case_id IS NULL AND $3 IS NOT NULL AND EXISTS(
                            SELECT 1 FROM invoices i JOIN invoice_items ii ON ii.firm_id=i.firm_id AND ii.invoice_id=i.id
                            LEFT JOIN time_entries te ON te.firm_id=ii.firm_id AND te.id=ii.time_entry_id
                            LEFT JOIN case_expenses ce ON ce.firm_id=ii.firm_id AND ce.id=ii.case_expense_id
                            WHERE i.firm_id=t.firm_id AND i.receivable_title_id=t.id AND i.client_contact_id=$2 AND i.status='emitida'
                              AND (te.legal_case_id=$3 OR ce.legal_case_id=$3))))
                      AND t.kind='receber' AND t.status IN ('aberto','parcial')
                      AND (EXISTS(SELECT 1 FROM invoices i WHERE i.firm_id=t.firm_id AND i.receivable_title_id=t.id AND i.status='emitida')
                           OR EXISTS(SELECT 1 FROM case_fee_event_titles ft WHERE ft.firm_id=t.firm_id AND ft.finance_title_id=t.id)))")
                    .bind(firm_id).bind(contact_id).bind(legal_case_id).scalar::<bool>().await?.unwrap_or(false);
                if has_open_fee_title {
                    return Err(field_error("fee_title_ids", "Selecione os títulos de honorários em aberto para esta retenção."));
                }
                if !confirm_free_standing_fee_retention {
                    return Err(field_error("confirm_free_standing_fee_retention", "Confirme a retenção sem título em aberto."));
                }
                Vec::new()
            } else {
                let mut titles = Vec::new();
                for title_id in &fee_title_ids {
                    let title = tx.query("SELECT t.id,(t.amount_cents-COALESCE((SELECT sum(s.principal_cents) FROM finance_title_settlements s
                            WHERE s.firm_id=t.firm_id AND s.title_id=t.id AND s.reversed_by_entry_id IS NULL),0))::bigint AS outstanding_cents
                        FROM finance_titles t JOIN finance_title_links l ON l.firm_id=t.firm_id AND l.title_id=t.id
                        WHERE t.firm_id=$1 AND t.id=$2 AND l.contact_id=$3
                          AND (l.legal_case_id IS NOT DISTINCT FROM $4 OR (l.legal_case_id IS NULL AND $4 IS NOT NULL AND EXISTS(
                                SELECT 1 FROM invoices i JOIN invoice_items ii ON ii.firm_id=i.firm_id AND ii.invoice_id=i.id
                                LEFT JOIN time_entries te ON te.firm_id=ii.firm_id AND te.id=ii.time_entry_id
                                LEFT JOIN case_expenses ce ON ce.firm_id=ii.firm_id AND ce.id=ii.case_expense_id
                                WHERE i.firm_id=t.firm_id AND i.receivable_title_id=t.id AND i.client_contact_id=$3 AND i.status='emitida'
                                  AND (te.legal_case_id=$4 OR ce.legal_case_id=$4))))
                          AND t.kind='receber' AND t.status IN ('aberto','parcial')
                          AND (EXISTS(SELECT 1 FROM invoices i WHERE i.firm_id=t.firm_id AND i.receivable_title_id=t.id AND i.status='emitida')
                               OR EXISTS(SELECT 1 FROM case_fee_event_titles ft WHERE ft.firm_id=t.firm_id AND ft.finance_title_id=t.id))")
                        .bind(firm_id).bind(title_id).bind(contact_id).bind(legal_case_id)
                        .select_one_as::<FeeTitleSnapshot>().await?.ok_or_else(|| laravel::abort(404))?;
                    if title.outstanding_cents <= 0 {
                        return Err(field_error("fee_title_ids", "Selecione títulos com saldo em aberto."));
                    }
                    titles.push(title);
                }
                let selected_balance = titles.iter().try_fold(0_i64, |total, title| total.checked_add(title.outstanding_cents))
                    .ok_or_else(|| field_error("fee_title_ids", "O saldo dos títulos excede o limite permitido."))?;
                if input.fee_cents > selected_balance {
                    return Err(field_error("fee_cents", "A retenção não pode exceder o saldo aberto dos títulos selecionados."));
                }
                titles
            }
        } else {
            if !fee_title_ids.is_empty() {
                return Err(field_error("fee_title_ids", "Selecione títulos somente quando houver retenção de honorários."));
            }
            Vec::new()
        };
        if input.fee_cents > 0 {
            match (input.authorization_id, retention_agreement_id) {
                (Some(authorization_id), None) => {
                    let authorization = tx.query("SELECT contact_id,legal_case_id,
                            (revoked_at IS NOT NULL AND (revoked_at AT TIME ZONE 'America/Sao_Paulo')::date <= $3::date),kind,signed_on::text
                        FROM fee_retention_authorizations WHERE firm_id=$1 AND id=$2 FOR SHARE")
                        .bind(firm_id).bind(authorization_id).bind(input.transferred_on)
                        .select_one_as::<(i64,Option<i64>,bool,String,Option<String>)>().await?.ok_or_else(|| laravel::abort(404))?;
                    let signed_after_transfer = authorization.3 == "autorizacao_especial"
                        && authorization.4.as_deref().is_some_and(|signed_on| signed_on > input.transferred_on);
                    if authorization.0 != contact_id || authorization.2 || signed_after_transfer || receipts.iter().any(|r| authorization.1.is_some_and(|case_id| r.legal_case_id != Some(case_id))) {
                        return Err(field_error("authorization_id", "A autorização está revogada ou não corresponde ao cliente e processo."));
                    }
                }
                (None, Some(agreement_id)) => {
                    let agreement = tx.query("SELECT a.legal_case_id,COALESCE(a.client_contact_id,lc.contact_id),a.retention_clause_encrypted IS NOT NULL,
                            a.effective_on <= $3::date AND NOT EXISTS(SELECT 1 FROM case_fee_agreements newer
                                WHERE newer.firm_id=a.firm_id AND newer.legal_case_id=a.legal_case_id
                                  AND newer.version>a.version AND newer.effective_on <= $3::date)
                        FROM case_fee_agreements a JOIN legal_cases lc ON lc.firm_id=a.firm_id AND lc.id=a.legal_case_id
                        WHERE a.firm_id=$1 AND a.id=$2 FOR SHARE OF a")
                        .bind(firm_id).bind(agreement_id).bind(input.transferred_on)
                        .select_one_as::<(i64,Option<i64>,bool,bool)>().await?
                        .ok_or_else(|| laravel::abort(404))?;
                    if agreement.1 != Some(contact_id)
                        || !agreement.2
                        || !agreement.3
                        || receipts.iter().any(|receipt| receipt.legal_case_id != Some(agreement.0))
                    {
                        return Err(field_error(
                            "case_fee_agreement_id",
                            "O acordo ou os recibos não correspondem ao cliente e processo selecionados.",
                        ));
                    }
                }
                _ => {
                    return Err(field_error(
                        "authorization_id",
                        "Registre uma autorização ou selecione um acordo com cláusula de retenção.",
                    ));
                }
            }
        }
        let statement_authorization_id = if input.fee_cents > 0 && retention_agreement_id.is_some() {
            None
        } else {
            input.authorization_id
        };
        let statement_fee_agreement_id = if input.fee_cents > 0 {
            retention_agreement_id
        } else {
            None
        };
        let year: i16 = input.transferred_on[..4].parse().map_err(|_| field_error("transferred_on", "Informe uma data válida."))?;
        let categories = tx.query("SELECT id,code FROM finance_categories WHERE firm_id=$1 AND code IN ('valores_terceiros','honorarios_contratuais','reembolso_despesas') AND active ORDER BY id FOR SHARE")
            .bind(firm_id).select_as::<(i64,String)>().await?;
        let liability = category(&categories,"valores_terceiros").ok_or_else(|| laravel::abort(404))?;
        let fees = category(&categories,"honorarios_contratuais").ok_or_else(|| laravel::abort(404))?;
        let reimbursements = category(&categories,"reembolso_despesas").ok_or_else(|| laravel::abort(404))?;
        let mut account_ids = vec![input.holding_account_id,input.firm_account_id,input.destination_account_id];
        account_ids.sort_unstable(); account_ids.dedup();
        for account_id in &account_ids {
            let active=tx.query("SELECT active FROM finance_accounts WHERE firm_id=$1 AND id=$2 FOR SHARE").bind(firm_id).bind(account_id).scalar::<bool>().await?.ok_or_else(||laravel::abort(404))?;
            if !active { return Err(field_error("account_id", "Selecione contas financeiras ativas.")); }
        }
        tx.query("INSERT INTO client_fund_statement_counters(firm_id,year,next_number) VALUES($1,$2,1) ON CONFLICT(firm_id,year) DO NOTHING").bind(firm_id).bind(year).insert().await?;
        let number=tx.query("SELECT next_number FROM client_fund_statement_counters WHERE firm_id=$1 AND year=$2 FOR UPDATE").bind(firm_id).bind(year).scalar::<i64>().await?.ok_or_else(||laravel::abort(500))?;
        tx.query("UPDATE client_fund_statement_counters SET next_number=next_number+1 WHERE firm_id=$1 AND year=$2").bind(firm_id).bind(year).update().await?;
        let statement_id=tx.query("INSERT INTO client_fund_statements(firm_id,contact_id,year,number,gross_cents,fees_cents,expenses_cents,tax_cents,net_cents,holding_account_id,destination_account_id,transferred_on,proof_reference_encrypted,tax_description_encrypted,created_by)
            VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12::date,$13,$14,$15) RETURNING id")
            .bind(firm_id).bind(contact_id).bind(year).bind(number).bind(gross_cents).bind(input.fee_cents).bind(expenses_cents).bind(input.tax_cents).bind(net_cents)
            .bind(input.holding_account_id).bind(input.destination_account_id).bind(input.transferred_on).bind(proof_reference).bind(tax_description).bind(input.created_by)
            .insert_returning_id().await?.ok_or_else(||laravel::abort(500))?;
        let competence=format!("{}-01",&input.transferred_on[..7]);
        let mut fee_entry_id=None;
        if input.fee_cents > 0 && fee_titles.is_empty() {
            fee_entry_id=Some(finance::create_entry_tx(tx,firm_id,finance::NewEntry{account_id:input.firm_account_id,category_id:fees,amount_cents:input.fee_cents,direction:"entrada",occurred_on:input.transferred_on,competence_month:&competence,description:"Honorários retidos conforme prestação de contas",contact_id:Some(contact_id),legal_case_id:None,created_by:input.created_by,audit_user_id:input.audit_user_id}).await?);
        }
        let mut settlement_plan = Vec::new();
        let mut fee_cents_left = input.fee_cents;
        for title in &fee_titles {
            if fee_cents_left == 0 { break; }
            let amount = title.outstanding_cents.min(fee_cents_left);
            settlement_plan.push((title.id, amount, None));
            fee_cents_left -= amount;
        }
        for expense in &expenses {
            if let Some(title_id) = expense.title_id {
                settlement_plan.push((title_id, expense.amount_cents, Some(expense.id)));
            }
        }
        settlement_plan.sort_by_key(|(title_id, _, expense_id)| (*title_id, expense_id.unwrap_or_default()));
        let mut expense_entries = Vec::new();
        for (title_id, amount, expense_id) in settlement_plan {
            // Statement retention may only partially settle an invoice-backed title. Queue any
            // provider charge cancellation in this transaction so a late payment is reconciled.
            crate::services::payments::cancel_title_charges_tx(tx, firm_id, title_id).await?;
            let entry_id = finance::settle_title_tx(tx, firm_id, title_id, finance::NewSettlement {
                account_id: input.firm_account_id, principal_cents: amount, acrescimo_cents: 0,
                desconto_cents: 0, paid_on: input.transferred_on, created_by: input.created_by,
                audit_user_id: input.audit_user_id,
            }).await?;
            if let Some(expense_id) = expense_id {
                expense_entries.push((expense_id, amount, entry_id));
            } else {
                let settlement_id = tx.query("SELECT id FROM finance_title_settlements WHERE firm_id=$1 AND entry_id=$2")
                    .bind(firm_id).bind(entry_id).scalar::<i64>().await?.ok_or_else(||laravel::abort(500))?;
                tx.query("INSERT INTO client_fund_statement_fee_settlements(firm_id,statement_id,title_id,settlement_id,amount_cents) VALUES($1,$2,$3,$4,$5)")
                    .bind(firm_id).bind(statement_id).bind(title_id).bind(settlement_id).bind(amount).insert().await?;
            }
        }
        for expense in &expenses {
            if expense.title_id.is_none() {
                let entry_id = finance::create_entry_tx(tx,firm_id,finance::NewEntry{account_id:input.firm_account_id,category_id:reimbursements,amount_cents:expense.amount_cents,direction:"entrada",occurred_on:input.transferred_on,competence_month:&expense.competence_month,description:"Reembolso de despesa retido em prestação de contas",contact_id:Some(contact_id),legal_case_id:Some(expense.legal_case_id),created_by:input.created_by,audit_user_id:input.audit_user_id}).await?;
                case_expenses::settle_client_fund_expense_tx(tx,firm_id,expense.id).await?;
                expense_entries.push((expense.id, expense.amount_cents, entry_id));
            }
        }
        let mut fees_left=input.fee_cents; let mut expenses_left=expenses_cents; let mut tax_left=input.tax_cents;
        for receipt in &receipts {
            let gross=receipt.remaining_cents;
            let fee=gross.min(fees_left); fees_left-=fee;
            let expense=gross.saturating_sub(fee).min(expenses_left); expenses_left-=expense;
            let tax=gross.saturating_sub(fee).saturating_sub(expense).min(tax_left); tax_left-=tax;
            let net=gross-fee-expense-tax;
            let payout_entry_id=if net>0 { Some(finance::create_entry_tx(tx,firm_id,finance::NewEntry{account_id:receipt.account_id,category_id:liability,amount_cents:net,direction:"saida",occurred_on:input.transferred_on,competence_month:&competence,description:"Repasse de valores ao cliente",contact_id:Some(contact_id),legal_case_id:None,created_by:input.created_by,audit_user_id:input.audit_user_id}).await?) } else { None };
            let fee_liability_entry_id=if fee>0 { Some(finance::create_entry_tx(tx,firm_id,finance::NewEntry{account_id:receipt.account_id,category_id:liability,amount_cents:fee,direction:"saida",occurred_on:input.transferred_on,competence_month:&competence,description:"Retenção autorizada de honorários",contact_id:Some(contact_id),legal_case_id:None,created_by:input.created_by,audit_user_id:input.audit_user_id}).await?) } else { None };
            let expense_liability_entry_id=if expense>0 { Some(finance::create_entry_tx(tx,firm_id,finance::NewEntry{account_id:receipt.account_id,category_id:liability,amount_cents:expense,direction:"saida",occurred_on:input.transferred_on,competence_month:&competence,description:"Retenção de reembolso de despesas",contact_id:Some(contact_id),legal_case_id:None,created_by:input.created_by,audit_user_id:input.audit_user_id}).await?) } else { None };
            let tax_liability_entry_id=if tax>0 { Some(finance::create_entry_tx(tx,firm_id,finance::NewEntry{account_id:receipt.account_id,category_id:liability,amount_cents:tax,direction:"saida",occurred_on:input.transferred_on,competence_month:&competence,description:"Tributo retido na prestação de contas",contact_id:Some(contact_id),legal_case_id:None,created_by:input.created_by,audit_user_id:input.audit_user_id}).await?) } else { None };
            tx.query("INSERT INTO client_fund_statement_items(firm_id,statement_id,receipt_id,legal_case_id,origin,cleared_on,gross_cents,fee_cents,expense_cents,tax_cents,net_cents,authorization_id,case_fee_agreement_id,fee_entry_id,payout_entry_id,fee_liability_entry_id,expense_liability_entry_id,tax_liability_entry_id)
                VALUES($1,$2,$3,$4,$5,$6::date,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18)")
                .bind(firm_id).bind(statement_id).bind(receipt.id).bind(receipt.legal_case_id).bind(&receipt.origin).bind(&receipt.cleared_on).bind(gross).bind(fee).bind(expense).bind(tax).bind(net)
                .bind(statement_authorization_id).bind(statement_fee_agreement_id).bind(fee_entry_id).bind(payout_entry_id).bind(fee_liability_entry_id).bind(expense_liability_entry_id).bind(tax_liability_entry_id).insert().await?;
        }
        for (expense_id,amount,entry_id) in &expense_entries {
            let expense = expenses.iter().find(|expense| expense.id == *expense_id).ok_or_else(||laravel::abort(500))?;
            tx.query("INSERT INTO client_fund_statement_expenses(firm_id,statement_id,expense_id,entry_id,amount_cents,previous_status,previous_funding_state)
                VALUES($1,$2,$3,$4,$5,$6,$7)")
                .bind(firm_id).bind(statement_id).bind(expense_id).bind(entry_id).bind(amount)
                .bind(&expense.status).bind(&expense.funding_state).insert().await?;
        }
        let remaining=tx.query("SELECT COALESCE(sum(r.gross_cents),0)-COALESCE(sum(x.used_cents),0) FROM client_fund_receipts r LEFT JOIN LATERAL (SELECT sum(i.gross_cents) used_cents FROM client_fund_statement_items i JOIN client_fund_statements s ON s.firm_id=i.firm_id AND s.id=i.statement_id WHERE i.firm_id=r.firm_id AND i.receipt_id=r.id AND NOT EXISTS(SELECT 1 FROM client_fund_statement_reversals sr WHERE sr.firm_id=s.firm_id AND sr.statement_id=s.id)) x ON TRUE WHERE r.firm_id=$1 AND r.contact_id=$2 AND NOT EXISTS(SELECT 1 FROM client_fund_receipt_reversals rr WHERE rr.firm_id=r.firm_id AND rr.receipt_id=r.id)")
            .bind(firm_id).bind(contact_id).scalar::<i64>().await?.unwrap_or(0);
        if remaining == 0 { tx.query("DELETE FROM client_fund_bank_details WHERE firm_id=$1 AND contact_id=$2").bind(firm_id).bind(contact_id).delete().await?; }
        let metadata = if let Some(agreement_id) = statement_fee_agreement_id {
            json!({"kind":"prestacao_contas","receipt_ids":receipt_ids,"expense_ids":expense_ids,"fee_basis_kind":"case_fee_agreement","case_fee_agreement_id":agreement_id})
        } else {
            json!({"kind":"prestacao_contas","receipt_ids":receipt_ids,"expense_ids":expense_ids})
        };
        audit(tx,firm_id,input.audit_user_id,"finance.client_fund.statement.created","ClientFundStatement",statement_id,metadata).await?;
        Ok(statement_id)
    }).await
}
