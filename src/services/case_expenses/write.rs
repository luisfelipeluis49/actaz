use laravel::db::Transaction;
use laravel::{crypt, db};
use serde_json::json;

use super::NewExpense;
use super::difference::{ensure_no_receivable_tx, ensure_not_lowered_tx};
use super::helpers::{
    active_payment_entry, audit, case_contact, field_error, require_expense_category, user_can_manage_tx,
    validate_expense,
};
use crate::services::finance;
use crate::support::lenient_encrypted::LenientEncrypted;

/// Stands in for a stored description that stays as it is, while the other fields are checked.
const KEPT: &str = "-";

/// The active payment of an expense: entry id, account, category, amount, occurred on, competence month, contact, case.
pub(super) type CurrentPayment = (i64, i64, i64, i64, String, String, Option<i64>, Option<i64>);

/// Where the payment entry of an expense is booked.
struct PaymentPosting<'a> {
    account_id: i64,
    occurred_on: &'a str,
    competence_month: &'a str,
    contact_id: Option<i64>,
}

pub async fn create(firm_id: i64, input: NewExpense<'_>) -> laravel::Result<i64> {
    validate_expense(&input)?;
    let description = crypt::encrypt_string(input.description.trim())?;
    let supplier = input.supplier.map(str::trim).map(crypt::encrypt_string).transpose()?;
    db::transaction(async |tx| create_expense_tx(tx, firm_id, &input, description, supplier).await).await
}

/// Inserts the expense and, when it is paid from an account, its payment entry.
async fn create_expense_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    input: &NewExpense<'_>,
    description: String,
    supplier: Option<String>,
) -> laravel::Result<i64> {
    tx.query("SELECT id FROM firms WHERE id=$1 FOR SHARE")
        .bind(firm_id)
        .select_as::<(i64,)>()
        .await?
        .first()
        .ok_or_else(|| laravel::abort(404))?;
    require_expense_category(tx, firm_id, input.category_id).await?;
    let contact_id = case_contact(tx, firm_id, input.legal_case_id).await?;
    let competence_month = format!("{}-01", &input.incurred_on[..7]);
    ensure_payment_account_active_tx(tx, firm_id, input.payment_account_id).await?;
    let id = insert_expense_tx(tx, firm_id, input, description, supplier).await?;
    audit(
        tx,
        firm_id,
        input.audit_user_id,
        "finance.expense.created",
        "CaseExpense",
        id,
        json!({"kind":"expense"}),
    )
    .await?;
    if let Some(account_id) = input.payment_account_id {
        let occurred_on = input.paid_on.unwrap_or(input.incurred_on);
        let posting = PaymentPosting {
            account_id,
            occurred_on,
            competence_month: &competence_month,
            contact_id,
        };
        post_payment_tx(tx, firm_id, id, input, &posting).await?;
    }
    Ok(id)
}

/// The payment account, when one is given, must be an active account of the firm.
async fn ensure_payment_account_active_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    account_id: Option<i64>,
) -> laravel::Result<()> {
    let Some(account_id) = account_id else {
        return Ok(());
    };
    let active = tx
        .query("SELECT active FROM finance_accounts WHERE firm_id=$1 AND id=$2 FOR SHARE")
        .bind(firm_id)
        .bind(account_id)
        .scalar::<bool>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if !active {
        return Err(field_error("payment_account_id", "Selecione uma conta ativa."));
    }
    Ok(())
}

/// Inserts the expense row with its encrypted description and supplier; returns its id.
async fn insert_expense_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    input: &NewExpense<'_>,
    description: String,
    supplier: Option<String>,
) -> laravel::Result<i64> {
    tx.query("INSERT INTO case_expenses (firm_id,legal_case_id,incurred_on,amount_cents,category_id,description_encrypted,supplier_encrypted,reimbursable,funding_state,paid_on,created_by) VALUES ($1,$2,$3::date,$4,$5,$6,$7,$8,$9,$10::date,$11) RETURNING id")
        .bind(firm_id).bind(input.legal_case_id).bind(input.incurred_on).bind(input.amount_cents)
        .bind(input.category_id).bind(description).bind(supplier).bind(input.reimbursable)
        .bind(input.funding_state).bind(input.paid_on).bind(input.created_by)
        .insert_returning_id().await?.ok_or_else(|| laravel::abort(500))
}

/// Books the expense's payment entry as an outgoing entry and links it to the expense.
async fn post_payment_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    expense_id: i64,
    input: &NewExpense<'_>,
    posting: &PaymentPosting<'_>,
) -> laravel::Result<()> {
    finance::ensure_open_tx(tx, firm_id, "paid_on", posting.occurred_on).await?;
    let entry_id = finance::create_entry_tx(
        tx,
        firm_id,
        finance::NewEntry {
            account_id: posting.account_id,
            category_id: input.category_id,
            amount_cents: input.amount_cents,
            direction: "saida",
            occurred_on: posting.occurred_on,
            competence_month: posting.competence_month,
            description: "Despesa processual",
            contact_id: posting.contact_id,
            legal_case_id: Some(input.legal_case_id),
            created_by: input.created_by,
            audit_user_id: input.audit_user_id,
        },
    )
    .await?;
    tx.query("INSERT INTO case_expense_payment_links (firm_id,expense_id,entry_id) VALUES ($1,$2,$3)")
        .bind(firm_id)
        .bind(expense_id)
        .bind(entry_id)
        .insert()
        .await?;
    Ok(())
}

pub async fn update(firm_id: i64, expense_id: i64, input: NewExpense<'_>) -> laravel::Result<()> {
    let (description, supplier) = next_texts(firm_id, expense_id, &input).await?;
    db::transaction(async |tx| update_expense_tx(tx, firm_id, expense_id, &input, description, supplier).await).await
}

/// The columns after the save. The form shows an unreadable text as an empty field, so an empty one keeps the stored
/// bytes (#519).
async fn next_texts(
    firm_id: i64,
    expense_id: i64,
    input: &NewExpense<'_>,
) -> laravel::Result<(LenientEncrypted<String>, LenientEncrypted<String>)> {
    let (description, supplier) = db::query!(
        "SELECT description_encrypted,supplier_encrypted FROM case_expenses WHERE firm_id={firm_id} AND id={expense_id}"
    )
    .select_one_as::<(LenientEncrypted<String>, LenientEncrypted<String>)>()
    .await?
    .ok_or_else(|| laravel::abort(404))?;
    let typed = input.description.trim();
    if !(typed.is_empty() && description.is_unreadable()) {
        validate_expense(input)?;
    } else {
        validate_expense(&NewExpense {
            description: KEPT,
            ..*input
        })?;
    }
    let typed = (!typed.is_empty()).then(|| typed.to_owned());
    let supplier_typed = input.supplier.map(|text| text.trim().to_owned());
    Ok((
        description.after_form(typed).await?,
        supplier.after_form(supplier_typed).await?,
    ))
}

/// Edits a registered expense, correcting its payment entry when the payment changed.
async fn update_expense_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    expense_id: i64,
    input: &NewExpense<'_>,
    description: LenientEncrypted<String>,
    supplier: LenientEncrypted<String>,
) -> laravel::Result<()> {
    let current_payment = load_editable_expense_tx(tx, firm_id, expense_id, input.audit_user_id).await?;
    ensure_not_lowered_tx(tx, (firm_id, expense_id), input.amount_cents).await?;
    ensure_update_categories_tx(tx, firm_id, input, current_payment.as_ref()).await?;
    ensure_update_accounts_tx(tx, firm_id, input, current_payment.as_ref()).await?;
    tx.query("SELECT id FROM legal_cases WHERE firm_id=$1 AND id=$2")
        .bind(firm_id)
        .bind(input.legal_case_id)
        .select_as::<(i64,)>()
        .await?
        .first()
        .ok_or_else(|| laravel::abort(404))?;
    let contact_id = case_contact(tx, firm_id, input.legal_case_id).await?;
    let keep_payment = input.funding_state != "paga_pelo_cliente";
    replace_payment_tx(
        tx,
        firm_id,
        expense_id,
        input,
        current_payment,
        contact_id,
        keep_payment,
    )
    .await?;
    save_expense_fields_tx(tx, firm_id, expense_id, input, description, supplier).await
}

/// Locks the firm and the expense; only registered expenses outside an invoice can be edited.
/// Returns the active payment, after checking the user may change a paid expense.
async fn load_editable_expense_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    expense_id: i64,
    audit_user_id: i64,
) -> laravel::Result<Option<CurrentPayment>> {
    tx.query("SELECT id FROM firms WHERE id=$1 FOR UPDATE")
        .bind(firm_id)
        .select_as::<(i64,)>()
        .await?
        .first()
        .ok_or_else(|| laravel::abort(404))?;
    let expense = tx
        .query("SELECT status,invoice_id FROM case_expenses WHERE firm_id=$1 AND id=$2 FOR UPDATE")
        .bind(firm_id)
        .bind(expense_id)
        .select_one_as::<(String, Option<i64>)>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if expense.0 != "registrada" {
        return Err(field_error("expense", "Só é possível editar despesas registradas."));
    }
    if expense.1.is_some() {
        return Err(field_error("expense", "A despesa está reservada em uma fatura."));
    }
    ensure_no_receivable_tx(tx, firm_id, expense_id).await?;
    let current_payment = active_payment_entry(tx, firm_id, expense_id).await?;
    if current_payment.is_some() && !user_can_manage_tx(tx, firm_id, audit_user_id).await? {
        return Err(laravel::abort(403));
    }
    Ok(current_payment)
}

/// The expense's category and the one it had before must both be active expense categories.
async fn ensure_update_categories_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    input: &NewExpense<'_>,
    current_payment: Option<&CurrentPayment>,
) -> laravel::Result<()> {
    let mut category_ids = vec![input.category_id];
    if let Some(payment) = current_payment {
        category_ids.push(payment.2);
    }
    category_ids.sort_unstable();
    category_ids.dedup();
    for category_id in category_ids {
        let category = tx
            .query("SELECT nature,active FROM finance_categories WHERE firm_id=$1 AND id=$2 FOR SHARE")
            .bind(firm_id)
            .bind(category_id)
            .select_one_as::<(String, bool)>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        if category_id == input.category_id && (category.0 != "despesa" || !category.1) {
            return Err(field_error("category_id", "Selecione uma categoria ativa de despesa."));
        }
    }
    Ok(())
}

/// The new payment account, and the one the payment used before, must exist; the new one must be active.
async fn ensure_update_accounts_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    input: &NewExpense<'_>,
    current_payment: Option<&CurrentPayment>,
) -> laravel::Result<()> {
    let mut account_ids = current_payment.map(|payment| vec![payment.1]).unwrap_or_default();
    account_ids.extend(input.payment_account_id);
    account_ids.sort_unstable();
    account_ids.dedup();
    for account_id in account_ids {
        let active = tx
            .query("SELECT active FROM finance_accounts WHERE firm_id=$1 AND id=$2 FOR SHARE")
            .bind(firm_id)
            .bind(account_id)
            .scalar::<bool>()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        if input.payment_account_id == Some(account_id) && !active {
            return Err(field_error("payment_account_id", "Selecione uma conta ativa."));
        }
    }
    Ok(())
}

/// Reverses the payment entry as a correction of the expense.
async fn reverse_payment_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    entry_id: i64,
    input: &NewExpense<'_>,
) -> laravel::Result<()> {
    let corrected_on = laravel::now().in_tz("America/Sao_Paulo")?.date().to_string();
    finance::reverse_entry_tx(
        tx,
        firm_id,
        entry_id,
        "Correção de despesa processual",
        input.created_by,
        input.audit_user_id,
        &corrected_on,
    )
    .await?;
    Ok(())
}

/// Brings the payment entry in line with the edited expense: corrects it when it changed, creates it when missing.
async fn replace_payment_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    expense_id: i64,
    input: &NewExpense<'_>,
    current_payment: Option<CurrentPayment>,
    contact_id: Option<i64>,
    keep_payment: bool,
) -> laravel::Result<()> {
    let Some(payment) = current_payment else {
        return post_missing_payment_tx(tx, firm_id, expense_id, input, contact_id, keep_payment).await;
    };
    let occurred_on = input.paid_on.unwrap_or(input.incurred_on);
    let competence_month = format!("{}-01", &input.incurred_on[..7]);
    let target_account_id = input.payment_account_id.unwrap_or(payment.1);
    if !payment_needs_replacement(
        &payment,
        input,
        target_account_id,
        occurred_on,
        &competence_month,
        contact_id,
        keep_payment,
    ) {
        return Ok(());
    }
    reverse_payment_tx(tx, firm_id, payment.0, input).await?;
    if keep_payment {
        let posting = PaymentPosting {
            account_id: target_account_id,
            occurred_on,
            competence_month: &competence_month,
            contact_id,
        };
        post_payment_tx(tx, firm_id, expense_id, input, &posting).await?;
    }
    Ok(())
}

/// An expense that had no payment gets one when it is kept as paid from an account.
async fn post_missing_payment_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    expense_id: i64,
    input: &NewExpense<'_>,
    contact_id: Option<i64>,
    keep_payment: bool,
) -> laravel::Result<()> {
    if let (true, Some(account_id)) = (keep_payment, input.payment_account_id) {
        let occurred_on = input.paid_on.unwrap_or(input.incurred_on);
        let competence_month = format!("{}-01", &input.incurred_on[..7]);
        let posting = PaymentPosting {
            account_id,
            occurred_on,
            competence_month: &competence_month,
            contact_id,
        };
        post_payment_tx(tx, firm_id, expense_id, input, &posting).await?;
    }
    Ok(())
}

/// True when the stored payment no longer matches the edited expense, or must go away altogether.
fn payment_needs_replacement(
    payment: &CurrentPayment,
    input: &NewExpense<'_>,
    target_account_id: i64,
    occurred_on: &str,
    competence_month: &str,
    contact_id: Option<i64>,
    keep_payment: bool,
) -> bool {
    !keep_payment
        || input.amount_cents != payment.3
        || input.category_id != payment.2
        || occurred_on != payment.4
        || competence_month != payment.5
        || contact_id != payment.6
        || Some(input.legal_case_id) != payment.7
        || target_account_id != payment.1
}

/// Writes the edited fields of the expense, inside the expense state guard, and audits the change.
async fn save_expense_fields_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    expense_id: i64,
    input: &NewExpense<'_>,
    description: LenientEncrypted<String>,
    supplier: LenientEncrypted<String>,
) -> laravel::Result<()> {
    tx.query("SET LOCAL actaz.case_expense_state='on'").statement().await?;
    tx.query("UPDATE case_expenses SET legal_case_id=$1,incurred_on=$2::date,amount_cents=$3,category_id=$4,description_encrypted=$5,supplier_encrypted=$6,reimbursable=$7,funding_state=$8,paid_on=$9::date,updated_at=now() WHERE firm_id=$10 AND id=$11")
        .bind(input.legal_case_id).bind(input.incurred_on).bind(input.amount_cents).bind(input.category_id)
        .bind(description).bind(supplier).bind(input.reimbursable).bind(input.funding_state).bind(input.paid_on)
        .bind(firm_id).bind(expense_id).update().await?;
    tx.query("SET LOCAL actaz.case_expense_state='off'").statement().await?;
    audit(
        tx,
        firm_id,
        input.audit_user_id,
        "finance.expense.updated",
        "CaseExpense",
        expense_id,
        json!({"kind":"expense"}),
    )
    .await?;
    Ok(())
}
