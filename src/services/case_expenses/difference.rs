//! What is still owed for an expense when a refund of the other party is undone after the client was charged (#519,
//! ADR 0099). A person charges it with a receivable of its own, or gives it up.
use laravel::db::{self, Transaction};
use serde_json::json;

use super::helpers::{audit, field_error, user_can_manage_tx};
use super::reimbursement::{lock_firm_tx, reimbursement_category_tx};
use crate::services::finance;

/// A difference as the page showed it.
pub struct ShownDifference {
    pub firm_id: i64,
    pub expense_id: i64,
    pub amount_cents: i64,
    pub membership_id: i64,
    pub actor_id: i64,
}

/// The expense behind a receivable: its case, the day of the cost and who was charged.
type Charged = (i64, String, i64);

/// Charges the client of the receivable that has the rest of the expense. Returns the new receivable.
pub async fn bill_difference(shown: &ShownDifference, due_on: &str) -> laravel::Result<i64> {
    let due = due_on
        .parse::<laravel::time::civil::Date>()
        .map_err(|_| field_error("due_on", "Informe um vencimento válido."))?
        .to_string();
    db::transaction(async |tx| {
        let charged = lock_difference_tx(tx, shown).await?;
        let title_id = create_title_tx(tx, shown, (charged, &due)).await?;
        settle_tx(tx, shown, Some(title_id)).await?;
        Ok(title_id)
    })
    .await
}

/// The firm will not charge it. An invoice that is cancelled later does not bring it back.
pub async fn give_up_difference(shown: &ShownDifference) -> laravel::Result<()> {
    db::transaction(async |tx| {
        lock_difference_tx(tx, shown).await?;
        settle_tx(tx, shown, None).await
    })
    .await
}

/// Two people can answer the same line, and another refund can be undone after the page was shown: whoever comes with
/// another amount than what is owed now is refused.
async fn lock_difference_tx(tx: &mut Transaction<'_>, shown: &ShownDifference) -> laravel::Result<Charged> {
    lock_firm_tx(tx, shown.firm_id).await?;
    if !user_can_manage_tx(tx, shown.firm_id, shown.actor_id).await? {
        return Err(laravel::abort(403));
    }
    let locked = tx.query("SELECT id FROM case_expenses WHERE firm_id=$1 AND id=$2 FOR UPDATE");
    let locked = locked
        .bind(shown.firm_id)
        .bind(shown.expense_id)
        .scalar::<i64>()
        .await?;
    locked.ok_or_else(|| laravel::abort(404))?;
    let owed = tx
        .query(
            "SELECT e.legal_case_id,e.incurred_on::text,tl.contact_id,case_expense_difference_cents(e.firm_id,e.id,TRUE)
             FROM case_expenses e
             JOIN case_expense_title_links l ON l.firm_id=e.firm_id AND l.expense_id=e.id AND l.active
             JOIN finance_title_links tl ON tl.firm_id=l.firm_id AND tl.title_id=l.title_id AND tl.contact_id IS NOT NULL
             WHERE e.firm_id=$1 AND e.id=$2",
        )
        .bind(shown.firm_id)
        .bind(shown.expense_id)
        .select_one_as::<(i64, String, i64, i64)>()
        .await?;
    match owed {
        Some((case_id, incurred_on, contact_id, cents)) if cents > 0 && cents == shown.amount_cents => {
            Ok((case_id, incurred_on, contact_id))
        }
        _ => Err(field_error(
            "amount_cents",
            "A diferença desta despesa mudou ou já foi resolvida. Atualize a página e confira.",
        )),
    }
}

/// An expense with a receivable for its difference stays as it is: the client would go on owing a part of an expense that
/// was cancelled or made smaller.
pub(super) async fn ensure_no_receivable_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    expense_id: i64,
) -> laravel::Result<()> {
    let charged = tx.query("SELECT case_expense_settled_differences_cents($1,$2,FALSE)");
    let charged = charged.bind(firm_id).bind(expense_id).scalar::<i64>().await?;
    if charged.unwrap_or(0) > 0 {
        return Err(field_error(
            "expense",
            "O cliente tem uma conta a receber com a diferença desta despesa. Cancele a conta antes.",
        ));
    }
    Ok(())
}

/// A part that the firm gave up is not owed any more, so a smaller expense could end up owed by nobody and in no list.
pub(super) async fn ensure_not_lowered_tx(
    tx: &mut Transaction<'_>,
    (firm_id, expense_id): (i64, i64),
    amount_cents: i64,
) -> laravel::Result<()> {
    let lowered = tx.query(
        "SELECT EXISTS(SELECT 1 FROM case_expenses e JOIN case_expense_differences d ON d.firm_id=e.firm_id AND d.expense_id=e.id
         WHERE e.firm_id=$1 AND e.id=$2 AND d.title_id IS NULL AND $3<e.amount_cents)",
    );
    let lowered = lowered.bind(firm_id).bind(expense_id).bind(amount_cents);
    if lowered.scalar::<bool>().await? == Some(true) {
        return Err(field_error(
            "amount_brl",
            "O escritório desistiu de cobrar uma parte desta despesa. Para diminuir o valor, cancele a despesa e lance-a de novo.",
        ));
    }
    Ok(())
}

/// What the firm did not get back from anybody, also when it gave up asking the client for it. A refund of the other
/// party pays this first: it is what a refund brings back that was undone to correct its day or its account.
pub(super) async fn unpaid_difference_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    expense_id: i64,
) -> laravel::Result<i64> {
    let cents = tx.query("SELECT case_expense_difference_cents($1,$2,FALSE)");
    let cents = cents.bind(firm_id).bind(expense_id).scalar::<i64>().await?;
    Ok(cents.unwrap_or(0))
}

/// While the client is asked for the difference, a refund of it would leave the client owing what the other party paid.
pub(super) async fn ensure_not_asked_for_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    expense_id: i64,
) -> laravel::Result<()> {
    let open = tx.query(
        "SELECT EXISTS(SELECT 1 FROM case_expense_differences d JOIN finance_titles t ON t.firm_id=d.firm_id AND t.id=d.title_id
         WHERE d.firm_id=$1 AND d.expense_id=$2 AND t.status IN ('aberto','parcial'))",
    );
    if open.bind(firm_id).bind(expense_id).scalar::<bool>().await? == Some(true) {
        return Err(field_error(
            "expense_id",
            "O cliente tem uma conta em aberto com a diferença desta despesa. Cancele essa conta antes de registrar o \
             reembolso (se ela já tem uma baixa, estorne a baixa primeiro).",
        ));
    }
    Ok(())
}

async fn create_title_tx(
    tx: &mut Transaction<'_>,
    shown: &ShownDifference,
    ((case_id, incurred_on, contact_id), due_on): (Charged, &str),
) -> laravel::Result<i64> {
    let today = laravel::now().in_tz("America/Sao_Paulo")?.date().to_string();
    let (year, month) = (&incurred_on[..4], &incurred_on[5..7]);
    let title = finance::NewTitle {
        kind: "receber",
        category_id: reimbursement_category_tx(tx, shown.firm_id).await?,
        default_account_id: None,
        contact_id: Some(contact_id),
        legal_case_id: Some(case_id),
        description: &format!("Diferença de reembolso de despesas — Ref. {month}/{year}"),
        document_number: None,
        issued_on: &today,
        due_on,
        competence_month: &format!("{year}-{month}-01"),
        amount_cents: shown.amount_cents,
        installments: 1,
        created_by: shown.membership_id,
        audit_user_id: shown.actor_id,
    };
    let ids = finance::create_titles_tx(tx, shown.firm_id, title).await?;
    ids.first().copied().ok_or_else(|| laravel::abort(500))
}

/// `title_id`: the receivable that charges the difference; `None` when it is given up.
async fn settle_tx(tx: &mut Transaction<'_>, shown: &ShownDifference, title_id: Option<i64>) -> laravel::Result<()> {
    tx.query(
        "INSERT INTO case_expense_differences(firm_id,expense_id,amount_cents,title_id,created_by) VALUES($1,$2,$3,$4,$5)",
    )
    .bind(shown.firm_id)
    .bind(shown.expense_id)
    .bind(shown.amount_cents)
    .bind(title_id)
    .bind(shown.membership_id)
    .insert()
    .await?;
    let action = match title_id {
        Some(_) => "finance.expense.difference_billed",
        None => "finance.expense.difference_given_up",
    };
    let metadata = json!({"kind":"difference","title_id":title_id});
    let (firm_id, actor_id) = (shown.firm_id, shown.actor_id);
    audit(tx, firm_id, actor_id, action, "CaseExpense", shown.expense_id, metadata).await
}
