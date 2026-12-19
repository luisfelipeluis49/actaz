use laravel::db;
use laravel::db::Transaction;
use serde_json::json;

use super::helpers::{audit, field_error};
use crate::services::finance;

/// An advance expense selected for reimbursement, with the amount still owed on it.
struct SelectedExpense {
    id: i64,
    remaining_cents: i64,
    funding_state: String,
    status: String,
    reimbursable: bool,
    incurred_on: String,
    contact_id: Option<i64>,
    has_receipt: bool,
    has_active_title: bool,
    invoice_id: Option<i64>,
}

/// The inputs of one reimbursement request: the selected expense ids and the requested due date.
struct ReimbursementRequest<'a> {
    firm_id: i64,
    ids: &'a [i64],
    due_on: &'a str,
    created_by: i64,
    audit_user_id: i64,
}

/// The data of the receivable title that collects a reimbursement.
struct ReimbursementTitle<'a> {
    category_id: i64,
    contact_id: i64,
    due_on: &'a str,
    selected: &'a [SelectedExpense],
    created_by: i64,
    audit_user_id: i64,
}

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
    let due_text = due.to_string();
    let request = ReimbursementRequest {
        firm_id,
        ids: &ids,
        due_on: &due_text,
        created_by,
        audit_user_id,
    };
    db::transaction(async |tx| request_reimbursement_tx(tx, &request).await).await
}

/// Creates the receivable for the selected advances and links them to it, all in one transaction.
async fn request_reimbursement_tx(
    tx: &mut Transaction<'_>,
    request: &ReimbursementRequest<'_>,
) -> laravel::Result<i64> {
    let firm_id = request.firm_id;
    lock_firm_tx(tx, firm_id).await?;
    let category_id = reimbursement_category_tx(tx, firm_id).await?;
    let selected = load_selected_expenses_tx(tx, firm_id, request.ids).await?;
    let contact_id = eligible_contact(&selected)?;
    ensure_client_contact_tx(tx, firm_id, contact_id).await?;
    let title = ReimbursementTitle {
        category_id,
        contact_id,
        due_on: request.due_on,
        selected: &selected,
        created_by: request.created_by,
        audit_user_id: request.audit_user_id,
    };
    let title_id = create_reimbursement_title_tx(tx, firm_id, &title).await?;
    link_expenses_to_title_tx(tx, firm_id, title_id, &selected).await?;
    mark_expenses_reimbursing_tx(tx, firm_id, request.ids).await?;
    audit(
        tx,
        firm_id,
        request.audit_user_id,
        "finance.expense.reimbursement_requested",
        "FinanceTitle",
        title_id,
        json!({"kind":"reembolso","expense_ids":request.ids}),
    )
    .await?;
    Ok(title_id)
}

/// Locks the firm row, so concurrent finance changes of the firm wait for this transaction.
pub(super) async fn lock_firm_tx(tx: &mut Transaction<'_>, firm_id: i64) -> laravel::Result<()> {
    tx.query("SELECT id FROM firms WHERE id=$1 FOR UPDATE")
        .bind(firm_id)
        .select_as::<(i64,)>()
        .await?
        .first()
        .ok_or_else(|| laravel::abort(404))?;
    Ok(())
}

/// The firm's reimbursement income category, which must be active.
async fn reimbursement_category_tx(tx: &mut Transaction<'_>, firm_id: i64) -> laravel::Result<i64> {
    tx.query("SELECT id FROM finance_categories WHERE firm_id=$1 AND code='reembolso_despesas' AND nature='receita' AND active FOR SHARE")
        .bind(firm_id).scalar::<i64>().await?.ok_or_else(|| laravel::abort(404))
}

/// Loads each selected expense with the amount still owed on it (its advance minus what the opponent already paid).
async fn load_selected_expenses_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    ids: &[i64],
) -> laravel::Result<Vec<SelectedExpense>> {
    let mut selected = Vec::new();
    for &expense_id in ids {
        let row = tx.query("SELECT e.amount_cents,e.funding_state,e.status,e.reimbursable,e.incurred_on::text,lc.contact_id,e.invoice_id FROM case_expenses e JOIN legal_cases lc ON lc.firm_id=e.firm_id AND lc.id=e.legal_case_id WHERE e.firm_id=$1 AND e.id=$2 FOR UPDATE OF e")
            .bind(firm_id).bind(expense_id).select_one_as::<(i64,String,String,bool,String,Option<i64>,Option<i64>)>().await?.ok_or_else(|| laravel::abort(404))?;
        let already_received = tx.query("SELECT COALESCE(sum(op.firm_cents) FILTER (WHERE op.firm_entry_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM finance_entries rev WHERE rev.firm_id=op.firm_id AND rev.reverses_entry_id=op.firm_entry_id)),0)::bigint FROM case_expense_opponent_reimbursements op WHERE op.firm_id=$1 AND op.expense_id=$2")
            .bind(firm_id).bind(expense_id).scalar::<i64>().await?.unwrap_or(0);
        let receipt = expense_flag_tx(
            tx,
            "SELECT EXISTS(SELECT 1 FROM case_expense_receipts WHERE firm_id=$1 AND expense_id=$2)",
            firm_id,
            expense_id,
        )
        .await?;
        let active_title = expense_flag_tx(
            tx,
            "SELECT EXISTS(SELECT 1 FROM case_expense_title_links WHERE firm_id=$1 AND expense_id=$2 AND active)",
            firm_id,
            expense_id,
        )
        .await?;
        selected.push(SelectedExpense {
            id: expense_id,
            remaining_cents: row.0.saturating_sub(already_received),
            funding_state: row.1,
            status: row.2,
            reimbursable: row.3,
            incurred_on: row.4,
            contact_id: row.5,
            has_receipt: receipt,
            has_active_title: active_title,
            invoice_id: row.6,
        });
    }
    Ok(selected)
}

/// Runs an `EXISTS` query on (firm, expense).
async fn expense_flag_tx(
    tx: &mut Transaction<'_>,
    sql: &'static str,
    firm_id: i64,
    expense_id: i64,
) -> laravel::Result<bool> {
    Ok(tx
        .query(sql)
        .bind(firm_id)
        .bind(expense_id)
        .scalar::<bool>()
        .await?
        .unwrap_or(false))
}

/// Checks that the selected expenses can be reimbursed together and returns their shared client.
fn eligible_contact(selected: &[SelectedExpense]) -> laravel::Result<i64> {
    let eligible = selected.iter().all(|row| {
        row.funding_state == "adiantada_escritorio_pendente"
            && row.status == "registrada"
            && row.reimbursable
            && row.remaining_cents > 0
            && !row.has_active_title
            && row.invoice_id.is_none()
    });
    if !eligible {
        return Err(field_error(
            "expense_ids",
            "Selecione despesas adiantadas pelo escritório ainda não reembolsadas.",
        ));
    }
    let missing: Vec<String> = selected
        .iter()
        .filter(|row| !row.has_receipt)
        .map(|row| row.id.to_string())
        .collect();
    if !missing.is_empty() {
        let message = format!("Inclua ao menos um comprovante nas despesas: {}.", missing.join(", "));
        return Err(field_error("missing_receipts", &message));
    }
    let contact_id = selected[0]
        .contact_id
        .ok_or_else(|| field_error("expense_ids", "As despesas precisam estar vinculadas a um cliente."))?;
    if !selected.iter().all(|row| row.contact_id == Some(contact_id)) {
        return Err(field_error("expense_ids", "Selecione despesas de um único cliente."));
    }
    Ok(contact_id)
}

/// The reimbursement is charged to a contact of type `client`.
async fn ensure_client_contact_tx(tx: &mut Transaction<'_>, firm_id: i64, contact_id: i64) -> laravel::Result<()> {
    let client_type = tx
        .query("SELECT contact_type FROM contacts WHERE firm_id=$1 AND id=$2")
        .bind(firm_id)
        .bind(contact_id)
        .scalar::<String>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if client_type != "client" {
        return Err(field_error("expense_ids", "O reembolso exige despesas de um cliente."));
    }
    Ok(())
}

/// Creates the receivable title for the total owed on the selected expenses, dated by their month.
async fn create_reimbursement_title_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    title: &ReimbursementTitle<'_>,
) -> laravel::Result<i64> {
    let amount = total_remaining(title.selected)?;
    let today = laravel::now().in_tz("America/Sao_Paulo")?.date().to_string();
    let month = title
        .selected
        .iter()
        .map(|row| &row.incurred_on[..7])
        .min()
        .unwrap_or(&today[..7]);
    let reference = format!("{}/{}", &month[5..7], &month[..4]);
    let competence_month = format!("{month}-01");
    let description = format!("Reembolso de despesas — Ref. {reference}");
    let title_ids = finance::create_titles_tx(
        tx,
        firm_id,
        finance::NewTitle {
            kind: "receber",
            category_id: title.category_id,
            default_account_id: None,
            contact_id: Some(title.contact_id),
            legal_case_id: None,
            description: &description,
            document_number: None,
            issued_on: &today,
            due_on: title.due_on,
            competence_month: &competence_month,
            amount_cents: amount,
            installments: 1,
            created_by: title.created_by,
            audit_user_id: title.audit_user_id,
        },
    )
    .await?;
    title_ids.first().copied().ok_or_else(|| laravel::abort(500))
}

/// The sum still owed on the selected expenses.
fn total_remaining(selected: &[SelectedExpense]) -> laravel::Result<i64> {
    selected
        .iter()
        .try_fold(0_i64, |sum, row| sum.checked_add(row.remaining_cents))
        .ok_or_else(|| field_error("expense_ids", "O total excede o limite permitido."))
}

/// Links each selected expense to the new title, with the amount it contributes.
async fn link_expenses_to_title_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    title_id: i64,
    selected: &[SelectedExpense],
) -> laravel::Result<()> {
    for row in selected {
        tx.query("INSERT INTO case_expense_title_links (firm_id,expense_id,title_id,allocation_cents,active) VALUES ($1,$2,$3,$4,TRUE)")
            .bind(firm_id).bind(row.id).bind(title_id).bind(row.remaining_cents).insert().await?;
    }
    Ok(())
}

/// Sets the selected expenses to `em_reembolso`, inside the expense state guard.
async fn mark_expenses_reimbursing_tx(tx: &mut Transaction<'_>, firm_id: i64, ids: &[i64]) -> laravel::Result<()> {
    tx.query("SET LOCAL actaz.case_expense_state='on'").statement().await?;
    for expense_id in ids {
        tx.query("UPDATE case_expenses SET status='em_reembolso',updated_at=now() WHERE firm_id=$1 AND id=$2")
            .bind(firm_id)
            .bind(expense_id)
            .update()
            .await?;
    }
    tx.query("SET LOCAL actaz.case_expense_state='off'").statement().await?;
    Ok(())
}

/// Checks that the account used for the receipt exists and is active.
pub(super) async fn ensure_active_account_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    account_id: i64,
) -> laravel::Result<()> {
    let active = tx
        .query("SELECT active FROM finance_accounts WHERE firm_id=$1 AND id=$2 FOR SHARE")
        .bind(firm_id)
        .bind(account_id)
        .scalar::<bool>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if !active {
        return Err(field_error("account_id", "Selecione uma conta ativa."));
    }
    Ok(())
}
