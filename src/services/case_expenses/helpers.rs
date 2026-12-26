use laravel::db::Transaction;
use laravel::validation::InvalidInput;

use super::{Expense, NewExpense, StoredExpense};
use crate::support::lenient_encrypted::{is_placeholder, placeholder_refused, shown};

pub(super) fn expense_from_row(row: StoredExpense) -> laravel::Result<Expense> {
    Ok(Expense {
        id: row.id,
        legal_case_id: Some(row.legal_case_id),
        case_reference: row.case_reference,
        contact_id: row.contact_id,
        contact_name: row.contact_name,
        incurred_on: row.incurred_on,
        amount_cents: row.amount_cents.to_string(),
        opponent_reimbursed_cents: row.opponent_reimbursed_cents.to_string(),
        category_id: row.category_id,
        category_name: row.category_name,
        description_unreadable: row.description.is_unreadable(),
        supplier_unreadable: row.supplier.is_unreadable(),
        description: shown(&row.description, "case_expenses", row.id),
        supplier: row.supplier.shown("case_expenses", row.id),
        reimbursable: row.reimbursable,
        funding_state: row.funding_state,
        status: row.status,
        paid_on: row.paid_on,
        receipt_count: row.receipt_count,
        reimbursement_title_id: row.reimbursement_title_id,
        receipts: Vec::new(),
    })
}

pub(super) fn validate_expense(input: &NewExpense<'_>) -> laravel::Result<()> {
    if [Some(input.description), input.supplier]
        .into_iter()
        .flatten()
        .any(is_placeholder)
    {
        return Err(placeholder_refused());
    }
    if input.amount_cents <= 0
        || input.description.trim().is_empty()
        || input.description.chars().count() > 140
        || input
            .supplier
            .is_some_and(|value| value.trim().is_empty() || value.chars().count() > 80)
        || ![
            "paga_pelo_cliente",
            "adiantada_escritorio_pendente",
            "adiantada_escritorio_ja_reembolsada",
        ]
        .contains(&input.funding_state)
        || (input.funding_state != "paga_pelo_cliente" && input.paid_on.is_none())
        || (input.payment_account_id.is_some() && input.funding_state == "paga_pelo_cliente")
    {
        return Err(field_error(
            "description",
            "Confira os dados da despesa, do custeio e do pagamento.",
        ));
    }
    Ok(())
}

pub(super) async fn require_expense_category(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    category_id: i64,
) -> laravel::Result<()> {
    let nature = tx
        .query("SELECT nature FROM finance_categories WHERE firm_id=$1 AND id=$2 AND active FOR SHARE")
        .bind(firm_id)
        .bind(category_id)
        .scalar::<String>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if nature != "despesa" {
        return Err(field_error("category_id", "Selecione uma categoria ativa de despesa."));
    }
    Ok(())
}

pub(super) async fn case_contact(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    legal_case_id: i64,
) -> laravel::Result<Option<i64>> {
    tx.query("SELECT contact_id FROM legal_cases WHERE firm_id=$1 AND id=$2")
        .bind(firm_id)
        .bind(legal_case_id)
        .scalar::<Option<i64>>()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

pub(super) async fn active_payment_entry(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    expense_id: i64,
) -> laravel::Result<Option<(i64, i64, i64, i64, String, String, Option<i64>, Option<i64>)>> {
    tx.query(
        "SELECT e.id,e.account_id,e.category_id,e.amount_cents,e.occurred_on::text,
            COALESCE(e.corrects_month,e.competence_month)::text,
            l.contact_id,l.legal_case_id
         FROM case_expense_payment_links p
         JOIN finance_entries e ON e.firm_id=p.firm_id AND e.id=p.entry_id
         LEFT JOIN finance_entry_links l ON l.firm_id=e.firm_id AND l.entry_id=e.id
         WHERE p.firm_id=$1 AND p.expense_id=$2
           AND NOT EXISTS(SELECT 1 FROM finance_entries r WHERE r.firm_id=e.firm_id AND r.reverses_entry_id=e.id)
         ORDER BY p.entry_id DESC LIMIT 1",
    )
    .bind(firm_id)
    .bind(expense_id)
    .select_one_as::<(i64, i64, i64, i64, String, String, Option<i64>, Option<i64>)>()
    .await
}

pub(super) async fn user_can_manage_tx(tx: &mut Transaction<'_>, firm_id: i64, user_id: i64) -> laravel::Result<bool> {
    Ok(tx
        .query(
            "SELECT EXISTS(SELECT 1 FROM firm_user fu
        JOIN profile_permission pp ON pp.profile_id=fu.profile_id
        JOIN permissions p ON p.id=pp.permission_id
        WHERE fu.firm_id=$1 AND fu.user_id=$2 AND fu.active AND p.key='finance.manage')",
        )
        .bind(firm_id)
        .bind(user_id)
        .scalar::<bool>()
        .await?
        .unwrap_or(false))
}

pub(super) async fn audit(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    user_id: i64,
    action: &str,
    subject: &str,
    id: i64,
    metadata: serde_json::Value,
) -> laravel::Result<()> {
    tx.query("INSERT INTO activity_log (firm_id,user_id,action,subject_type,subject_id,metadata,created_at) VALUES ($1,$2,$3,$4,$5,$6,now())")
        .bind(firm_id).bind(user_id).bind(action).bind(subject).bind(id).bind(metadata).insert().await?;
    Ok(())
}

pub(super) fn field_error(field: &str, message: &str) -> laravel::Error {
    let mut errors = InvalidInput::new();
    errors.add(field, message);
    errors.into()
}
