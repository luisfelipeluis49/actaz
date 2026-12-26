use laravel::db;
use laravel::db::Transaction;
use serde_json::{Value, json};

use super::difference::{ensure_not_asked_for_tx, unpaid_difference_tx};
use super::helpers::{audit, case_contact, field_error, user_can_manage_tx};
use super::reimbursement::{ensure_active_account_tx, lock_firm_tx};
use super::settlement::lock_title_expenses_tx;
use crate::services::finance;

/// The receivable title that an expense is linked to.
struct LinkedTitle {
    id: i64,
    allocation_cents: i64,
    category_id: i64,
    status: String,
}

/// The expense fields needed to split an opponent reimbursement.
struct OpponentExpense {
    amount_cents: i64,
    funding_state: String,
    legal_case_id: i64,
}

/// The inputs shared by every write of one opponent reimbursement.
struct OpponentReceipt<'a> {
    firm_id: i64,
    expense_id: i64,
    account_id: i64,
    received_on: &'a str,
    created_by: i64,
    audit_user_id: i64,
}

/// What an opponent receipt settles: the expense, its open title, and the amounts owed to the firm and the client.
struct ReceiptPlan {
    expense: OpponentExpense,
    pending_advance: bool,
    open_title: Option<LinkedTitle>,
    income_category: Option<i64>,
    firm_share: i64,
    firm_cents: i64,
    client_cents: i64,
}

/// Where the received amount went: the firm's share and the client's share, with their ledger entries.
struct Split {
    firm_cents: i64,
    client_cents: i64,
    firm_entry_id: Option<i64>,
    client_entry_id: Option<i64>,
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
    let receipt = OpponentReceipt {
        firm_id,
        expense_id,
        account_id,
        received_on,
        created_by,
        audit_user_id,
    };
    db::transaction(async |tx| record_opponent_receipt_tx(tx, &receipt, amount_cents).await).await
}

/// What a part of an opponent payment is for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    /// What an invoice left out because of a refund that was undone later: income of the firm.
    Difference,
    /// The receivable of the client or the advance, and then the client.
    Expense,
}

/// Books an opponent payment: first the difference that nobody paid, then the expense. Returns the first entry.
async fn record_opponent_receipt_tx(
    tx: &mut Transaction<'_>,
    receipt: &OpponentReceipt<'_>,
    amount_cents: i64,
) -> laravel::Result<i64> {
    ensure_can_receive_tx(tx, receipt).await?;
    finance::ensure_open_tx(tx, receipt.firm_id, "received_on", receipt.received_on).await?;
    ensure_not_asked_for_tx(tx, receipt.firm_id, receipt.expense_id).await?;
    let unpaid = unpaid_difference_tx(tx, receipt.firm_id, receipt.expense_id).await?;
    let difference = unpaid.min(amount_cents);
    let mut first_entry = None;
    for (part, cents) in [
        (Part::Difference, difference),
        (Part::Expense, amount_cents - difference),
    ] {
        if cents > 0 {
            let entry_id = record_part_tx(tx, receipt, part, cents).await?;
            first_entry = first_entry.or(Some(entry_id));
        }
    }
    first_entry.ok_or_else(|| laravel::abort(500))
}

/// The firm's share settles the title or is income, the client's share goes to client funds.
async fn record_part_tx(
    tx: &mut Transaction<'_>,
    receipt: &OpponentReceipt<'_>,
    part: Part,
    amount_cents: i64,
) -> laravel::Result<i64> {
    let plan = plan_receipt_tx(tx, receipt, part, amount_cents).await?;
    let split = post_receipt_entries_tx(tx, receipt, &plan).await?;
    insert_opponent_reimbursement_tx(tx, receipt, amount_cents, &split).await?;
    if plan.pending_advance && plan.open_title.is_none() && plan.firm_cents >= plan.firm_share {
        mark_advance_reimbursed_tx(tx, receipt.firm_id, receipt.expense_id).await?;
    }
    let return_entry_id = split
        .firm_entry_id
        .or(split.client_entry_id)
        .ok_or_else(|| laravel::abort(500))?;
    let metadata = reimbursement_metadata(&split, plan.open_title.as_ref().map(|title| title.id))?;
    audit(
        tx,
        receipt.firm_id,
        receipt.audit_user_id,
        "finance.expense.opponent_reimbursed",
        "CaseExpense",
        receipt.expense_id,
        metadata,
    )
    .await?;
    Ok(return_entry_id)
}

/// Locks the firm, checks the user may manage it and that the expense exists.
async fn ensure_can_receive_tx(tx: &mut Transaction<'_>, receipt: &OpponentReceipt<'_>) -> laravel::Result<()> {
    let (firm_id, expense_id) = (receipt.firm_id, receipt.expense_id);
    lock_firm_tx(tx, firm_id).await?;
    if !user_can_manage_tx(tx, firm_id, receipt.audit_user_id).await? {
        return Err(laravel::abort(403));
    }
    tx.query("SELECT id FROM case_expenses WHERE firm_id=$1 AND id=$2")
        .bind(firm_id)
        .bind(expense_id)
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    Ok(())
}

/// Locks the categories that a receipt can use. Returns the one for the firm's share, if it is active.
async fn income_category_tx(tx: &mut Transaction<'_>, firm_id: i64) -> laravel::Result<Option<i64>> {
    let categories = tx.query("SELECT id,code,nature,active FROM finance_categories WHERE firm_id=$1 AND code IN ('reembolso_despesas','valores_terceiros') ORDER BY id FOR SHARE")
        .bind(firm_id).select_as::<(i64,String,String,bool)>().await?;
    let income = |row: &(i64, String, String, bool)| row.1 == "reembolso_despesas" && row.2 == "receita" && row.3;
    Ok(categories.into_iter().find(income).map(|row| row.0))
}

/// Reads what the receipt settles: the expense, its linked title, the income category and the firm/client split.
async fn plan_receipt_tx(
    tx: &mut Transaction<'_>,
    receipt: &OpponentReceipt<'_>,
    part: Part,
    amount_cents: i64,
) -> laravel::Result<ReceiptPlan> {
    let firm_id = receipt.firm_id;
    let income_category = income_category_tx(tx, firm_id).await?;
    ensure_active_account_tx(tx, firm_id, receipt.account_id).await?;
    let linked_title = load_linked_title_tx(tx, firm_id, receipt.expense_id).await?;
    if let Some(title) = &linked_title {
        lock_title_expenses_tx(tx, firm_id, title.id).await?;
    }
    let expense = load_opponent_expense_tx(tx, firm_id, receipt.expense_id).await?;
    let pending_advance = part == Part::Expense && expense.funding_state == "adiantada_escritorio_pendente";
    let firm_share = match part {
        Part::Difference => amount_cents,
        Part::Expense => firm_share_tx(tx, firm_id, receipt, &expense, linked_title.as_ref()).await?,
    };
    let open_title =
        linked_title.filter(|title| pending_advance && matches!(title.status.as_str(), "aberto" | "parcial"));
    let firm_cents = amount_cents.min(firm_share);
    let client_cents = amount_cents - firm_cents;
    if firm_cents > 0 && income_category.is_none() {
        return Err(laravel::abort(404));
    }
    Ok(ReceiptPlan {
        expense,
        pending_advance,
        open_title,
        income_category,
        firm_share,
        firm_cents,
        client_cents,
    })
}

/// Writes the title settlement, the firm income entry and the client funds receipt; returns their ids.
async fn post_receipt_entries_tx(
    tx: &mut Transaction<'_>,
    receipt: &OpponentReceipt<'_>,
    plan: &ReceiptPlan,
) -> laravel::Result<Split> {
    let mut firm_entry_id = match &plan.open_title {
        Some(title) => settle_open_title_tx(tx, receipt, title, plan.income_category, plan.firm_cents).await?,
        None => None,
    };
    let contact_id = case_contact(tx, receipt.firm_id, plan.expense.legal_case_id).await?;
    if plan.firm_cents > 0 && plan.open_title.is_none() {
        let category_id = plan.income_category.unwrap();
        firm_entry_id =
            Some(record_firm_income_tx(tx, receipt, &plan.expense, category_id, plan.firm_cents, contact_id).await?);
    }
    let client_entry_id = record_client_share_tx(tx, receipt, &plan.expense, contact_id, plan.client_cents).await?;
    Ok(Split {
        firm_cents: plan.firm_cents,
        client_cents: plan.client_cents,
        firm_entry_id,
        client_entry_id,
    })
}

/// The title that the expense is currently linked to through an active link, if any.
async fn load_linked_title_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    expense_id: i64,
) -> laravel::Result<Option<LinkedTitle>> {
    let active_link = tx.query("SELECT title_id,allocation_cents FROM case_expense_title_links WHERE firm_id=$1 AND expense_id=$2 AND active")
        .bind(firm_id).bind(expense_id).select_one_as::<(i64,i64)>().await?;
    let Some((title_id, allocation_cents)) = active_link else {
        return Ok(None);
    };
    let (id, category_id, status, _amount_cents, _competence_month) = tx.query("SELECT id,category_id,status,amount_cents,competence_month::text FROM finance_titles WHERE firm_id=$1 AND id=$2 FOR UPDATE")
        .bind(firm_id).bind(title_id).select_one_as::<(i64,i64,String,i64,String)>().await?.ok_or_else(|| laravel::abort(404))?;
    Ok(Some(LinkedTitle {
        id,
        allocation_cents,
        category_id,
        status,
    }))
}

/// Loads the expense that receives the opponent payment; cancelled expenses cannot be reimbursed.
async fn load_opponent_expense_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    expense_id: i64,
) -> laravel::Result<OpponentExpense> {
    let (amount_cents, funding_state, status, legal_case_id, _incurred_on) = tx.query("SELECT amount_cents,funding_state,status,legal_case_id,incurred_on::text FROM case_expenses WHERE firm_id=$1 AND id=$2 FOR UPDATE")
        .bind(firm_id).bind(expense_id).select_one_as::<(i64,String,String,i64,String)>().await?.ok_or_else(|| laravel::abort(404))?;
    if status == "cancelada" {
        return Err(field_error(
            "expense_id",
            "Não é possível registrar reembolso para uma despesa cancelada.",
        ));
    }
    Ok(OpponentExpense {
        amount_cents,
        funding_state,
        legal_case_id,
    })
}

/// The firm's share of the receipt: what is still unpaid on the open title, or the advance not yet reimbursed.
async fn firm_share_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    receipt: &OpponentReceipt<'_>,
    expense: &OpponentExpense,
    linked: Option<&LinkedTitle>,
) -> laravel::Result<i64> {
    let pending_advance = expense.funding_state == "adiantada_escritorio_pendente";
    match linked {
        Some(title) if pending_advance && matches!(title.status.as_str(), "aberto" | "parcial") => {
            let paid_share = tx.query("SELECT COALESCE(sum(a.amount_cents),0)::bigint
                FROM case_expense_settlement_allocations a JOIN finance_title_settlements s ON s.firm_id=a.firm_id AND s.id=a.settlement_id
                WHERE a.firm_id=$1 AND a.title_id=$2 AND a.expense_id=$3 AND s.reversed_by_entry_id IS NULL")
                .bind(firm_id).bind(title.id).bind(receipt.expense_id).scalar::<i64>().await?.unwrap_or(0);
            Ok(title.allocation_cents.saturating_sub(paid_share))
        }
        None if pending_advance => {
            let already_received = tx.query("SELECT COALESCE(sum(op.firm_cents) FILTER (WHERE op.firm_entry_id IS NOT NULL AND NOT EXISTS(
                    SELECT 1 FROM finance_entries rev WHERE rev.firm_id=op.firm_id AND rev.reverses_entry_id=op.firm_entry_id)),0)::bigint
                  + case_expense_settled_differences_cents($1,$2,FALSE)
                FROM case_expense_opponent_reimbursements op WHERE op.firm_id=$1 AND op.expense_id=$2")
                .bind(firm_id).bind(receipt.expense_id).scalar::<i64>().await?.unwrap_or(0);
            Ok(expense.amount_cents.saturating_sub(already_received))
        }
        _ => Ok(0),
    }
}

/// Settles the firm's part against the open title; returns the settlement entry, if one was made.
async fn settle_open_title_tx(
    tx: &mut Transaction<'_>,
    receipt: &OpponentReceipt<'_>,
    title: &LinkedTitle,
    income_category: Option<i64>,
    firm_cents: i64,
) -> laravel::Result<Option<i64>> {
    if Some(title.category_id) != income_category {
        return Err(field_error(
            "expense_id",
            "A categoria do título não é compatível com o reembolso.",
        ));
    }
    if firm_cents <= 0 {
        return Ok(None);
    }
    let entry_id = finance::settle_title_from_opponent_tx(
        tx,
        receipt.firm_id,
        title.id,
        receipt.expense_id,
        finance::NewSettlement {
            account_id: receipt.account_id,
            principal_cents: firm_cents,
            acrescimo_cents: 0,
            desconto_cents: 0,
            paid_on: receipt.received_on,
            created_by: receipt.created_by,
            audit_user_id: receipt.audit_user_id,
        },
    )
    .await?;
    Ok(Some(entry_id))
}

/// Records the firm's income entry for an expense without an open title.
async fn record_firm_income_tx(
    tx: &mut Transaction<'_>,
    receipt: &OpponentReceipt<'_>,
    expense: &OpponentExpense,
    category_id: i64,
    firm_cents: i64,
    contact_id: Option<i64>,
) -> laravel::Result<i64> {
    let competence_month = format!("{}-01", &receipt.received_on[..7]);
    finance::create_entry_tx(
        tx,
        receipt.firm_id,
        finance::NewEntry {
            account_id: receipt.account_id,
            category_id,
            amount_cents: firm_cents,
            direction: "entrada",
            occurred_on: receipt.received_on,
            competence_month: &competence_month,
            description: "Reembolso pela parte contrária",
            contact_id,
            legal_case_id: Some(expense.legal_case_id),
            created_by: receipt.created_by,
            audit_user_id: receipt.audit_user_id,
        },
    )
    .await
}

/// Credits the client's share of the receipt to the client funds; returns its entry, if any.
async fn record_client_share_tx(
    tx: &mut Transaction<'_>,
    receipt: &OpponentReceipt<'_>,
    expense: &OpponentExpense,
    contact_id: Option<i64>,
    client_cents: i64,
) -> laravel::Result<Option<i64>> {
    if client_cents <= 0 {
        return Ok(None);
    }
    let contact_id = contact_id.ok_or_else(|| field_error("expense_id", "Vincule a despesa a um cliente."))?;
    let client_fund_id = crate::services::client_funds::create_receipt_tx(
        tx,
        receipt.firm_id,
        crate::services::client_funds::NewReceipt {
            contact_id,
            legal_case_id: Some(expense.legal_case_id),
            origin: "reembolso_parte_contraria",
            gross_cents: client_cents,
            cleared_on: receipt.received_on,
            description: "Reembolso da parte contrária destinado ao cliente",
            account_id: receipt.account_id,
            created_by: receipt.created_by,
            audit_user_id: receipt.audit_user_id,
        },
    )
    .await?;
    tx.query("SELECT entry_id FROM client_fund_receipts WHERE firm_id=$1 AND id=$2")
        .bind(receipt.firm_id)
        .bind(client_fund_id)
        .scalar::<i64>()
        .await
}

/// Stores the reimbursement row that ties the received amount to its split and entries.
async fn insert_opponent_reimbursement_tx(
    tx: &mut Transaction<'_>,
    receipt: &OpponentReceipt<'_>,
    amount_cents: i64,
    split: &Split,
) -> laravel::Result<()> {
    tx.query("INSERT INTO case_expense_opponent_reimbursements(firm_id,expense_id,account_id,amount_cents,firm_cents,client_cents,received_on,firm_entry_id,client_entry_id,created_by)
            VALUES($1,$2,$3,$4,$5,$6,$7::date,$8,$9,$10)")
        .bind(receipt.firm_id).bind(receipt.expense_id).bind(receipt.account_id).bind(amount_cents).bind(split.firm_cents).bind(split.client_cents)
        .bind(receipt.received_on).bind(split.firm_entry_id).bind(split.client_entry_id).bind(receipt.created_by).insert().await?;
    Ok(())
}

/// An advance fully reimbursed by the opponent is marked as such, inside the expense state guard.
async fn mark_advance_reimbursed_tx(tx: &mut Transaction<'_>, firm_id: i64, expense_id: i64) -> laravel::Result<()> {
    tx.query("SET LOCAL actaz.case_expense_state='on'").statement().await?;
    tx.query("UPDATE case_expenses SET funding_state='adiantada_escritorio_ja_reembolsada',status='reembolsada',updated_at=now() WHERE firm_id=$1 AND id=$2")
        .bind(firm_id).bind(expense_id).update().await?;
    tx.query("SET LOCAL actaz.case_expense_state='off'").statement().await?;
    Ok(())
}

/// The audit metadata, naming whichever entries and title the receipt produced.
fn reimbursement_metadata(split: &Split, title_id: Option<i64>) -> laravel::Result<Value> {
    Ok(match (split.firm_entry_id, split.client_entry_id, title_id) {
        (Some(firm_entry_id), Some(client_entry_id), Some(title_id)) => {
            json!({"kind":"opponent_reimbursement","firm_entry_id":firm_entry_id,"client_entry_id":client_entry_id,"title_id":title_id})
        }
        (Some(firm_entry_id), Some(client_entry_id), None) => {
            json!({"kind":"opponent_reimbursement","firm_entry_id":firm_entry_id,"client_entry_id":client_entry_id})
        }
        (Some(entry_id), None, Some(title_id)) => {
            json!({"kind":"opponent_reimbursement","entry_id":entry_id,"title_id":title_id})
        }
        (Some(entry_id), None, None) | (None, Some(entry_id), None) => {
            json!({"kind":"opponent_reimbursement","entry_id":entry_id})
        }
        (None, Some(entry_id), Some(title_id)) => {
            json!({"kind":"opponent_reimbursement","entry_id":entry_id,"title_id":title_id})
        }
        _ => return Err(laravel::abort(500)),
    })
}
