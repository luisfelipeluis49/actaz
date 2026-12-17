use laravel::db;
use serde_json::json;

use super::helpers::{audit, case_contact, field_error, user_can_manage_tx};
use super::settlement::lock_title_expenses_tx;
use crate::services::finance;

pub async fn request_reimbursement(
    firm_id: i64,
    expense_ids: &[i64],
    due_on: &str,
    created_by: i64,
    audit_user_id: i64,
) -> laravel::Result<i64> {
    // TODO(#48): apply IPCA from each expense's paid_on date and legal interest only from this due date.
    if expense_ids.is_empty() || expense_ids.len() > 250 {
        return Err(field_error("expense_ids", "Selecione despesas para reembolso."));
    }
    let due = due_on
        .parse::<laravel::time::civil::Date>()
        .map_err(|_| field_error("due_on", "Informe um vencimento válido."))?;
    let mut ids = expense_ids.to_vec();
    ids.sort_unstable();
    ids.dedup();
    db::transaction(async |tx| {
        tx.query("SELECT id FROM firms WHERE id=$1 FOR UPDATE").bind(firm_id).select_as::<(i64,)>().await?.first().ok_or_else(|| laravel::abort(404))?;
        let category_id = tx.query("SELECT id FROM finance_categories WHERE firm_id=$1 AND code='reembolso_despesas' AND nature='receita' AND active FOR SHARE")
            .bind(firm_id).scalar::<i64>().await?.ok_or_else(|| laravel::abort(404))?;
        let mut selected = Vec::new();
        for expense_id in &ids {
            let row = tx.query("SELECT e.amount_cents,e.funding_state,e.status,e.reimbursable,e.incurred_on::text,lc.contact_id,e.invoice_id FROM case_expenses e JOIN legal_cases lc ON lc.firm_id=e.firm_id AND lc.id=e.legal_case_id WHERE e.firm_id=$1 AND e.id=$2 FOR UPDATE OF e")
                .bind(firm_id).bind(expense_id).select_one_as::<(i64,String,String,bool,String,Option<i64>,Option<i64>)>().await?.ok_or_else(|| laravel::abort(404))?;
            let already_received = tx.query("SELECT COALESCE(sum(op.firm_cents) FILTER (WHERE op.firm_entry_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM finance_entries rev WHERE rev.firm_id=op.firm_id AND rev.reverses_entry_id=op.firm_entry_id)),0)::bigint FROM case_expense_opponent_reimbursements op WHERE op.firm_id=$1 AND op.expense_id=$2")
                .bind(firm_id).bind(expense_id).scalar::<i64>().await?.unwrap_or(0);
            let receipt = tx.query("SELECT EXISTS(SELECT 1 FROM case_expense_receipts WHERE firm_id=$1 AND expense_id=$2)").bind(firm_id).bind(expense_id).scalar::<bool>().await?.unwrap_or(false);
            let active_title = tx.query("SELECT EXISTS(SELECT 1 FROM case_expense_title_links WHERE firm_id=$1 AND expense_id=$2 AND active)")
                .bind(firm_id).bind(expense_id).scalar::<bool>().await?.unwrap_or(false);
            selected.push((*expense_id,row.0.saturating_sub(already_received),row.1,row.2,row.3,row.4,row.5,receipt,active_title,row.6));
        }
        let eligible = selected.iter().all(|row| row.2 == "adiantada_escritorio_pendente" && row.3 == "registrada" && row.4 && row.1 > 0 && !row.8 && row.9.is_none());
        if !eligible { return Err(field_error("expense_ids", "Selecione despesas adiantadas pelo escritório ainda não reembolsadas.")); }
        let missing = selected.iter().filter(|row| !row.7).map(|row| row.0.to_string()).collect::<Vec<_>>();
        if !missing.is_empty() { return Err(field_error("missing_receipts", &format!("Inclua ao menos um comprovante nas despesas: {}.", missing.join(", ")))); }
        let contact_id = selected[0].6.ok_or_else(|| field_error("expense_ids", "As despesas precisam estar vinculadas a um cliente."))?;
        let same_client = selected.iter().all(|row| row.6 == Some(contact_id));
        if !same_client { return Err(field_error("expense_ids", "Selecione despesas de um único cliente.")); }
        let client_type = tx.query("SELECT contact_type FROM contacts WHERE firm_id=$1 AND id=$2")
            .bind(firm_id).bind(contact_id).scalar::<String>().await?.ok_or_else(|| laravel::abort(404))?;
        if client_type != "client" { return Err(field_error("expense_ids", "O reembolso exige despesas de um cliente.")); }
        let amount = selected.iter().try_fold(0_i64, |sum,row| sum.checked_add(row.1)).ok_or_else(|| field_error("expense_ids", "O total excede o limite permitido."))?;
        let today = laravel::now().in_tz("America/Sao_Paulo")?.date().to_string();
        let month = selected.iter().map(|row| &row.5[..7]).min().unwrap_or(&today[..7]);
        let reference = format!("{}/{}", &month[5..7], &month[..4]);
        let due_on = due.to_string();
        let competence_month = format!("{month}-01");
        let title_description = format!("Reembolso de despesas — Ref. {reference}");
        let title_ids = finance::create_titles_tx(
            tx,
            firm_id,
            finance::NewTitle {
                kind: "receber",
                category_id,
                default_account_id: None,
                contact_id: Some(contact_id),
                legal_case_id: None,
                description: &title_description,
                document_number: None,
                issued_on: &today,
                due_on: &due_on,
                competence_month: &competence_month,
                amount_cents: amount,
                installments: 1,
                created_by,
                audit_user_id,
            },
        )
        .await?;
        let title_id = *title_ids.first().ok_or_else(|| laravel::abort(500))?;
        for (expense_id,allocation_cents, ..) in &selected {
            tx.query("INSERT INTO case_expense_title_links (firm_id,expense_id,title_id,allocation_cents,active) VALUES ($1,$2,$3,$4,TRUE)")
                .bind(firm_id).bind(expense_id).bind(title_id).bind(allocation_cents).insert().await?;
        }
        tx.query("SET LOCAL actaz.case_expense_state='on'").statement().await?;
        for expense_id in &ids {
            tx.query("UPDATE case_expenses SET status='em_reembolso',updated_at=now() WHERE firm_id=$1 AND id=$2")
                .bind(firm_id).bind(expense_id).update().await?;
        }
        tx.query("SET LOCAL actaz.case_expense_state='off'").statement().await?;
        audit(tx, firm_id, audit_user_id, "finance.expense.reimbursement_requested", "FinanceTitle", title_id,
            json!({"kind":"reembolso","expense_ids":ids})).await?;
        Ok(title_id)
    }).await
}

pub async fn opponent_reimbursement(
    firm_id: i64,
    expense_id: i64,
    account_id: i64,
    amount_cents: i64,
    received_on: &str,
    created_by: i64,
    audit_user_id: i64,
) -> laravel::Result<i64> {
    if amount_cents <= 0 || received_on.parse::<laravel::time::civil::Date>().is_err() {
        return Err(field_error(
            "amount_brl",
            "Informe um valor positivo e uma data válida.",
        ));
    }
    db::transaction(async |tx| {
        tx.query("SELECT id FROM firms WHERE id=$1 FOR UPDATE").bind(firm_id).select_as::<(i64,)>().await?.first().ok_or_else(|| laravel::abort(404))?;
        if !user_can_manage_tx(tx, firm_id, audit_user_id).await? { return Err(laravel::abort(403)); }
        tx.query("SELECT id FROM case_expenses WHERE firm_id=$1 AND id=$2")
            .bind(firm_id).bind(expense_id).scalar::<i64>().await?.ok_or_else(|| laravel::abort(404))?;
        let categories = tx.query("SELECT id,code,nature,active FROM finance_categories WHERE firm_id=$1 AND code IN ('reembolso_despesas','valores_terceiros') ORDER BY id FOR SHARE")
            .bind(firm_id).select_as::<(i64,String,String,bool)>().await?;
        let active = tx.query("SELECT active FROM finance_accounts WHERE firm_id=$1 AND id=$2 FOR SHARE")
            .bind(firm_id).bind(account_id).scalar::<bool>().await?.ok_or_else(|| laravel::abort(404))?;
        if !active { return Err(field_error("account_id", "Selecione uma conta ativa.")); }
        let active_link = tx.query("SELECT title_id,allocation_cents FROM case_expense_title_links WHERE firm_id=$1 AND expense_id=$2 AND active")
            .bind(firm_id).bind(expense_id).select_one_as::<(i64,i64)>().await?;
        let linked_title = if let Some((title_id,share)) = active_link {
            let title = tx.query("SELECT id,category_id,status,amount_cents,competence_month::text FROM finance_titles WHERE firm_id=$1 AND id=$2 FOR UPDATE")
                .bind(firm_id).bind(title_id).select_one_as::<(i64,i64,String,i64,String)>().await?.ok_or_else(|| laravel::abort(404))?;
            Some((title.0,share,title.1,title.2,title.3,title.4))
        } else { None };
        if let Some((title_id,_,_,_,_,_)) = linked_title.as_ref() {
            lock_title_expenses_tx(tx, firm_id, *title_id).await?;
        }
        let expense = tx.query("SELECT amount_cents,funding_state,status,legal_case_id,incurred_on::text FROM case_expenses WHERE firm_id=$1 AND id=$2 FOR UPDATE")
            .bind(firm_id).bind(expense_id).select_one_as::<(i64,String,String,i64,String)>().await?.ok_or_else(|| laravel::abort(404))?;
        if expense.2 == "cancelada" {
            return Err(field_error("expense_id", "Não é possível registrar reembolso para uma despesa cancelada."));
        }
        let pending_advance = expense.1 == "adiantada_escritorio_pendente";
        let income_category = categories.iter().find(|row| row.1 == "reembolso_despesas" && row.2 == "receita" && row.3).map(|row| row.0);
        let mut firm_share = 0_i64;
        let open_title = linked_title.as_ref().filter(|row| pending_advance && matches!(row.3.as_str(), "aberto" | "parcial"));
        if let Some((title_id, allocation_cents, _, _, _, _)) = open_title {
            let paid_share = tx.query("SELECT COALESCE(sum(a.amount_cents),0)::bigint
                FROM case_expense_settlement_allocations a JOIN finance_title_settlements s ON s.firm_id=a.firm_id AND s.id=a.settlement_id
                WHERE a.firm_id=$1 AND a.title_id=$2 AND a.expense_id=$3 AND s.reversed_by_entry_id IS NULL")
                .bind(firm_id).bind(title_id).bind(expense_id).scalar::<i64>().await?.unwrap_or(0);
            firm_share = allocation_cents.saturating_sub(paid_share);
        } else if pending_advance && linked_title.is_none() {
            let already_received = tx.query("SELECT COALESCE(sum(op.firm_cents) FILTER (WHERE op.firm_entry_id IS NOT NULL AND NOT EXISTS(
                    SELECT 1 FROM finance_entries rev WHERE rev.firm_id=op.firm_id AND rev.reverses_entry_id=op.firm_entry_id)),0)::bigint
                FROM case_expense_opponent_reimbursements op WHERE op.firm_id=$1 AND op.expense_id=$2")
                .bind(firm_id).bind(expense_id).scalar::<i64>().await?.unwrap_or(0);
            firm_share = expense.0.saturating_sub(already_received);
        }
        let firm_cents = amount_cents.min(firm_share);
        let client_cents = amount_cents - firm_cents;
        if firm_cents > 0 && income_category.is_none() { return Err(laravel::abort(404)); }
        let mut firm_entry_id = None;
        if let Some((title_id, _, title_category, _, _, _)) = open_title {
            if Some(*title_category) != income_category {
                return Err(field_error("expense_id", "A categoria do título não é compatível com o reembolso."));
            }
            if firm_cents > 0 {
                firm_entry_id = Some(finance::settle_title_from_opponent_tx(tx, firm_id, *title_id, expense_id, finance::NewSettlement {
                    account_id, principal_cents: firm_cents, acrescimo_cents: 0, desconto_cents: 0,
                    paid_on: received_on, created_by, audit_user_id,
                }).await?);
            }
        }
        let contact_id = case_contact(tx, firm_id, expense.3).await?;
        if firm_cents > 0 && open_title.is_none() {
            firm_entry_id = Some(finance::create_entry_tx(tx, firm_id, finance::NewEntry {
                account_id, category_id: income_category.unwrap(), amount_cents: firm_cents, direction: "entrada",
                occurred_on: received_on, competence_month: &format!("{}-01", &received_on[..7]),
                description: "Reembolso pela parte contrária", contact_id, legal_case_id: Some(expense.3), created_by, audit_user_id,
            }).await?);
        }
        let mut client_entry_id = None;
        if client_cents > 0 {
            let client_fund_id = crate::services::client_funds::create_receipt_tx(
                tx,
                firm_id,
                crate::services::client_funds::NewReceipt {
                    contact_id: contact_id.ok_or_else(|| field_error("expense_id", "Vincule a despesa a um cliente."))?,
                    legal_case_id: Some(expense.3),
                    origin: "reembolso_parte_contraria",
                    gross_cents: client_cents,
                    cleared_on: received_on,
                    description: "Reembolso da parte contrária destinado ao cliente",
                    account_id,
                    created_by,
                    audit_user_id,
                },
            )
            .await?;
            client_entry_id = tx.query("SELECT entry_id FROM client_fund_receipts WHERE firm_id=$1 AND id=$2")
                .bind(firm_id).bind(client_fund_id).scalar::<i64>().await?;
        }
        let title_id = open_title.map(|row| row.0);
        tx.query("INSERT INTO case_expense_opponent_reimbursements(firm_id,expense_id,account_id,amount_cents,firm_cents,client_cents,received_on,firm_entry_id,client_entry_id,created_by)
            VALUES($1,$2,$3,$4,$5,$6,$7::date,$8,$9,$10)")
            .bind(firm_id).bind(expense_id).bind(account_id).bind(amount_cents).bind(firm_cents).bind(client_cents)
            .bind(received_on).bind(firm_entry_id).bind(client_entry_id).bind(created_by).insert().await?;
        if pending_advance && open_title.is_none() && firm_cents >= firm_share {
            tx.query("SET LOCAL actaz.case_expense_state='on'").statement().await?;
            tx.query("UPDATE case_expenses SET funding_state='adiantada_escritorio_ja_reembolsada',status='reembolsada',updated_at=now() WHERE firm_id=$1 AND id=$2")
                .bind(firm_id).bind(expense_id).update().await?;
            tx.query("SET LOCAL actaz.case_expense_state='off'").statement().await?;
        }
        let return_entry_id = firm_entry_id.or(client_entry_id).ok_or_else(|| laravel::abort(500))?;
        let metadata = match (firm_entry_id,client_entry_id,title_id) {
            (Some(firm_entry_id),Some(client_entry_id),Some(title_id)) => json!({"kind":"opponent_reimbursement","firm_entry_id":firm_entry_id,"client_entry_id":client_entry_id,"title_id":title_id}),
            (Some(firm_entry_id),Some(client_entry_id),None) => json!({"kind":"opponent_reimbursement","firm_entry_id":firm_entry_id,"client_entry_id":client_entry_id}),
            (Some(entry_id),None,Some(title_id)) => json!({"kind":"opponent_reimbursement","entry_id":entry_id,"title_id":title_id}),
            (Some(entry_id),None,None) | (None,Some(entry_id),None) => json!({"kind":"opponent_reimbursement","entry_id":entry_id}),
            (None,Some(entry_id),Some(title_id)) => json!({"kind":"opponent_reimbursement","entry_id":entry_id,"title_id":title_id}),
            _ => return Err(laravel::abort(500)),
        };
        audit(tx,firm_id,audit_user_id,"finance.expense.opponent_reimbursed","CaseExpense",expense_id,metadata).await?;
        Ok(return_entry_id)
    }).await
}
