use laravel::{crypt, db};
use serde_json::json;

use super::NewExpense;
use super::helpers::{
    active_payment_entry, audit, case_contact, field_error, require_expense_category, user_can_manage_tx,
    validate_expense,
};
use crate::services::finance;

pub async fn create(firm_id: i64, input: NewExpense<'_>) -> laravel::Result<i64> {
    validate_expense(&input)?;
    let description = crypt::encrypt_string(input.description.trim())?;
    let supplier = input.supplier.map(str::trim).map(crypt::encrypt_string).transpose()?;
    db::transaction(async |tx| {
        tx.query("SELECT id FROM firms WHERE id=$1 FOR SHARE")
            .bind(firm_id)
            .select_as::<(i64,)>()
            .await?
            .first()
            .ok_or_else(|| laravel::abort(404))?;
        require_expense_category(tx, firm_id, input.category_id).await?;
        let contact_id = case_contact(tx, firm_id, input.legal_case_id).await?;
        let competence_month = format!("{}-01", &input.incurred_on[..7]);
        let active_account = if let Some(account_id) = input.payment_account_id {
            tx.query("SELECT active FROM finance_accounts WHERE firm_id=$1 AND id=$2 FOR SHARE")
                .bind(firm_id)
                .bind(account_id)
                .scalar::<bool>()
                .await?
                .ok_or_else(|| laravel::abort(404))?
        } else {
            false
        };
        if input.payment_account_id.is_some() && !active_account {
            return Err(field_error("payment_account_id", "Selecione uma conta ativa."));
        }
        let id = tx
            .query("INSERT INTO case_expenses (firm_id,legal_case_id,incurred_on,amount_cents,category_id,description_encrypted,supplier_encrypted,reimbursable,funding_state,paid_on,created_by) VALUES ($1,$2,$3::date,$4,$5,$6,$7,$8,$9,$10::date,$11) RETURNING id")
            .bind(firm_id).bind(input.legal_case_id).bind(input.incurred_on).bind(input.amount_cents)
            .bind(input.category_id).bind(description).bind(supplier).bind(input.reimbursable)
            .bind(input.funding_state).bind(input.paid_on).bind(input.created_by)
            .insert_returning_id().await?.ok_or_else(|| laravel::abort(500))?;
        audit(tx, firm_id, input.audit_user_id, "finance.expense.created", "CaseExpense", id,
            json!({"kind":"expense"})).await?;
        if let Some(account_id) = input.payment_account_id {
            let entry_id = finance::create_entry_tx(
                tx,
                firm_id,
                finance::NewEntry {
                    account_id,
                    category_id: input.category_id,
                    amount_cents: input.amount_cents,
                    direction: "saida",
                    occurred_on: input.paid_on.unwrap_or(input.incurred_on),
                    competence_month: &competence_month,
                    description: "Despesa processual",
                    contact_id,
                    legal_case_id: Some(input.legal_case_id),
                    created_by: input.created_by,
                    audit_user_id: input.audit_user_id,
                },
            )
            .await?;
            tx.query("INSERT INTO case_expense_payment_links (firm_id,expense_id,entry_id) VALUES ($1,$2,$3)")
                .bind(firm_id).bind(id).bind(entry_id).insert().await?;
        }
        Ok(id)
    }).await
}

pub async fn update(firm_id: i64, expense_id: i64, input: NewExpense<'_>) -> laravel::Result<()> {
    validate_expense(&input)?;
    let description = crypt::encrypt_string(input.description.trim())?;
    let supplier = input.supplier.map(str::trim).map(crypt::encrypt_string).transpose()?;
    db::transaction(async |tx| {
        tx.query("SELECT id FROM firms WHERE id=$1 FOR UPDATE").bind(firm_id).select_as::<(i64,)>().await?.first().ok_or_else(|| laravel::abort(404))?;
        let expense = tx.query("SELECT status,invoice_id FROM case_expenses WHERE firm_id=$1 AND id=$2 FOR UPDATE")
            .bind(firm_id).bind(expense_id).select_one_as::<(String,Option<i64>)>().await?.ok_or_else(|| laravel::abort(404))?;
        if expense.0 != "registrada" { return Err(field_error("expense", "Só é possível editar despesas registradas.")); }
        if expense.1.is_some() { return Err(field_error("expense", "A despesa está reservada em uma fatura.")); }
        let current_payment = active_payment_entry(tx, firm_id, expense_id).await?;
        if current_payment.is_some() && !user_can_manage_tx(tx, firm_id, input.audit_user_id).await? {
            return Err(laravel::abort(403));
        }
        let mut category_ids = vec![input.category_id];
        if let Some(payment) = &current_payment { category_ids.push(payment.2); }
        category_ids.sort_unstable();
        category_ids.dedup();
        for category_id in category_ids {
            let category = tx.query("SELECT nature,active FROM finance_categories WHERE firm_id=$1 AND id=$2 FOR SHARE")
                .bind(firm_id).bind(category_id).select_one_as::<(String,bool)>().await?.ok_or_else(|| laravel::abort(404))?;
            if category_id == input.category_id && (category.0 != "despesa" || !category.1) {
                return Err(field_error("category_id", "Selecione uma categoria ativa de despesa."));
            }
        }
        let mut account_ids = current_payment.as_ref().map(|payment| vec![payment.1]).unwrap_or_default();
        account_ids.extend(input.payment_account_id);
        account_ids.sort_unstable();
        account_ids.dedup();
        for account_id in account_ids {
            let active = tx.query("SELECT active FROM finance_accounts WHERE firm_id=$1 AND id=$2 FOR SHARE")
                .bind(firm_id).bind(account_id).scalar::<bool>().await?.ok_or_else(|| laravel::abort(404))?;
            if input.payment_account_id == Some(account_id) && !active {
                return Err(field_error("payment_account_id", "Selecione uma conta ativa."));
            }
        }
        tx.query("SELECT id FROM legal_cases WHERE firm_id=$1 AND id=$2")
            .bind(firm_id).bind(input.legal_case_id).select_as::<(i64,)>().await?.first().ok_or_else(|| laravel::abort(404))?;
        let contact_id = case_contact(tx, firm_id, input.legal_case_id).await?;
        let occurred_on = input.paid_on.unwrap_or(input.incurred_on);
        let keep_payment = input.funding_state != "paga_pelo_cliente";
        if let Some(payment) = current_payment {
            let target_account_id = input.payment_account_id.unwrap_or(payment.1);
            let new_competence = format!("{}-01", &input.incurred_on[..7]);
            let needs_replacement = !keep_payment
                || input.amount_cents != payment.3
                || input.category_id != payment.2
                || occurred_on != payment.4
                || new_competence != payment.5
                || contact_id != payment.6
                || Some(input.legal_case_id) != payment.7
                || target_account_id != payment.1;
            if needs_replacement {
                let corrected_on = laravel::now().in_tz("America/Sao_Paulo")?.date().to_string();
                finance::reverse_entry_tx(
                    tx,
                    firm_id,
                    payment.0,
                    "Correção de despesa processual",
                    input.created_by,
                    input.audit_user_id,
                    &corrected_on,
                )
                .await?;
                if keep_payment {
                    let entry_id = finance::create_entry_tx(
                        tx,
                        firm_id,
                        finance::NewEntry {
                            account_id: target_account_id,
                            category_id: input.category_id,
                            amount_cents: input.amount_cents,
                            direction: "saida",
                            occurred_on,
                            competence_month: &new_competence,
                            description: "Despesa processual",
                            contact_id,
                            legal_case_id: Some(input.legal_case_id),
                            created_by: input.created_by,
                            audit_user_id: input.audit_user_id,
                        },
                    )
                    .await?;
                    tx.query("INSERT INTO case_expense_payment_links (firm_id,expense_id,entry_id) VALUES ($1,$2,$3)")
                        .bind(firm_id).bind(expense_id).bind(entry_id).insert().await?;
                }
            }
        } else if keep_payment && let Some(account_id) = input.payment_account_id {
            let entry_id = finance::create_entry_tx(
                tx,
                firm_id,
                finance::NewEntry {
                    account_id,
                    category_id: input.category_id,
                    amount_cents: input.amount_cents,
                    direction: "saida",
                    occurred_on,
                    competence_month: &format!("{}-01", &input.incurred_on[..7]),
                    description: "Despesa processual",
                    contact_id,
                    legal_case_id: Some(input.legal_case_id),
                    created_by: input.created_by,
                    audit_user_id: input.audit_user_id,
                },
            )
            .await?;
            tx.query("INSERT INTO case_expense_payment_links (firm_id,expense_id,entry_id) VALUES ($1,$2,$3)")
                .bind(firm_id).bind(expense_id).bind(entry_id).insert().await?;
        }
        tx.query("SET LOCAL actaz.case_expense_state='on'").statement().await?;
        tx.query("UPDATE case_expenses SET legal_case_id=$1,incurred_on=$2::date,amount_cents=$3,category_id=$4,description_encrypted=$5,supplier_encrypted=$6,reimbursable=$7,funding_state=$8,paid_on=$9::date,updated_at=now() WHERE firm_id=$10 AND id=$11")
            .bind(input.legal_case_id).bind(input.incurred_on).bind(input.amount_cents).bind(input.category_id)
            .bind(description).bind(supplier).bind(input.reimbursable).bind(input.funding_state).bind(input.paid_on)
            .bind(firm_id).bind(expense_id).update().await?;
        tx.query("SET LOCAL actaz.case_expense_state='off'").statement().await?;
        audit(tx, firm_id, input.audit_user_id, "finance.expense.updated", "CaseExpense", expense_id,
            json!({"kind":"expense"})).await?;
        Ok(())
    }).await
}

pub async fn cancel(
    firm_id: i64,
    expense_id: i64,
    reason: &str,
    created_by: i64,
    audit_user_id: i64,
) -> laravel::Result<()> {
    if reason.trim().is_empty() || reason.chars().count() > 160 {
        return Err(field_error(
            "reason",
            "Informe o motivo do cancelamento (até 160 caracteres).",
        ));
    }
    let encrypted_reason = crypt::encrypt_string(reason.trim())?;
    db::transaction(async |tx| {
        tx.query("SELECT id FROM firms WHERE id=$1 FOR UPDATE").bind(firm_id).select_as::<(i64,)>().await?.first().ok_or_else(|| laravel::abort(404))?;
        let expense = tx.query("SELECT id,invoice_id FROM case_expenses WHERE firm_id=$1 AND id=$2 AND status='registrada' FOR UPDATE")
            .bind(firm_id).bind(expense_id).select_one_as::<(i64,Option<i64>)>().await?.ok_or_else(|| laravel::abort(404))?;
        if expense.1.is_some() { return Err(field_error("expense", "A despesa está reservada em uma fatura.")); }
        let payment = active_payment_entry(tx, firm_id, expense_id).await?;
        if payment.is_some() && !user_can_manage_tx(tx, firm_id, audit_user_id).await? {
            return Err(laravel::abort(403));
        }
        if let Some(payment) = &payment {
            tx.query("SELECT id FROM finance_categories WHERE firm_id=$1 AND id=$2 FOR SHARE")
                .bind(firm_id).bind(payment.2).select_as::<(i64,)>().await?.first().ok_or_else(|| laravel::abort(404))?;
            tx.query("SELECT id FROM finance_accounts WHERE firm_id=$1 AND id=$2 FOR SHARE")
                .bind(firm_id).bind(payment.1).select_as::<(i64,)>().await?.first().ok_or_else(|| laravel::abort(404))?;
        }
        if let Some(payment) = payment {
            let reversed_on = laravel::now().in_tz("America/Sao_Paulo")?.date().to_string();
            finance::reverse_entry_tx_with_text(
                tx,
                firm_id,
                payment.0,
                finance::ReverseEntryText {
                    reason: "Estorno de despesa",
                    description: "Estorno de despesa",
                },
                created_by,
                audit_user_id,
                &reversed_on,
            )
            .await?;
        }
        tx.query("SET LOCAL actaz.case_expense_state='on'").statement().await?;
        tx.query("UPDATE case_expenses SET status='cancelada',cancellation_reason_encrypted=$1,updated_at=now() WHERE firm_id=$2 AND id=$3")
            .bind(encrypted_reason).bind(firm_id).bind(expense_id).update().await?;
        tx.query("SET LOCAL actaz.case_expense_state='off'").statement().await?;
        audit(tx, firm_id, audit_user_id, "finance.expense.cancelled", "CaseExpense", expense_id,
            json!({"kind":"expense"})).await?;
        Ok(())
    }).await
}
