use laravel::db::Transaction;

use super::helpers::field_error;

/// One settlement's allocation context: the title it pays, the settlement row and its source.
#[derive(Clone, Copy)]
struct Allocation<'a> {
    firm_id: i64,
    title_id: i64,
    settlement_id: i64,
    source: &'a str,
}

pub(crate) async fn lock_title_expenses_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    title_id: i64,
) -> laravel::Result<()> {
    tx.query(
        "SELECT e.id FROM case_expense_title_links l JOIN case_expenses e ON e.firm_id=l.firm_id AND e.id=l.expense_id
        WHERE l.firm_id=$1 AND l.title_id=$2 AND l.active ORDER BY e.id FOR UPDATE OF e",
    )
    .bind(firm_id)
    .bind(title_id)
    .select_as::<(i64,)>()
    .await?;
    Ok(())
}

/// Client settlements allocate oldest first; opposing-party receipts stay with their recorded expense.
pub(crate) async fn allocate_settlement_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    title_id: i64,
    settlement_id: i64,
    principal_cents: i64,
    source: &str,
    opposing_expense_id: Option<i64>,
) -> laravel::Result<()> {
    let shares = load_title_shares_tx(tx, firm_id, title_id).await?;
    if shares.is_empty() {
        return Ok(());
    }
    let allocation = Allocation {
        firm_id,
        title_id,
        settlement_id,
        source,
    };
    if source == "opposing_party" {
        let expense_id = opposing_expense_id.ok_or_else(|| laravel::abort(500))?;
        return allocate_opposing_party_tx(tx, allocation, expense_id, principal_cents, &shares).await;
    }
    allocate_oldest_first_tx(tx, allocation, principal_cents, &shares).await
}

/// Title expense links as `(expense_id, allocation_cents, incurred_on)`, oldest expense first.
async fn load_title_shares_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    title_id: i64,
) -> laravel::Result<Vec<(i64, i64, String)>> {
    tx.query(
        "SELECT l.expense_id,l.allocation_cents,e.incurred_on::text
        FROM case_expense_title_links l JOIN case_expenses e ON e.firm_id=l.firm_id AND e.id=l.expense_id
        WHERE l.firm_id=$1 AND l.title_id=$2 AND l.active ORDER BY e.incurred_on,e.id",
    )
    .bind(firm_id)
    .bind(title_id)
    .select_as::<(i64, i64, String)>()
    .await
}

async fn allocate_opposing_party_tx(
    tx: &mut Transaction<'_>,
    allocation: Allocation<'_>,
    expense_id: i64,
    principal_cents: i64,
    shares: &[(i64, i64, String)],
) -> laravel::Result<()> {
    let allocation_cents = shares
        .iter()
        .find(|share| share.0 == expense_id)
        .map(|share| share.1)
        .ok_or_else(|| field_error("expense_id", "A despesa não pertence ao título de reembolso."))?;
    let allocated = allocated_to_expense_tx(tx, allocation.firm_id, allocation.title_id, expense_id).await?;
    let remaining = allocation_cents.saturating_sub(allocated);
    if principal_cents > remaining {
        return Err(field_error(
            "principal_brl",
            "A baixa excede o saldo da despesa vinculada.",
        ));
    }
    insert_allocation_tx(tx, allocation, expense_id, principal_cents).await
}

async fn allocate_oldest_first_tx(
    tx: &mut Transaction<'_>,
    allocation: Allocation<'_>,
    principal_cents: i64,
    shares: &[(i64, i64, String)],
) -> laravel::Result<()> {
    let mut remaining = principal_cents;
    for (expense_id, allocation_cents, _) in shares {
        if remaining == 0 {
            break;
        }
        let allocated = allocated_to_expense_tx(tx, allocation.firm_id, allocation.title_id, *expense_id).await?;
        let share_left = allocation_cents.saturating_sub(allocated);
        let amount = remaining.min(share_left);
        if amount > 0 {
            insert_allocation_tx(tx, allocation, *expense_id, amount).await?;
            remaining -= amount;
        }
    }
    if remaining != 0 {
        return Err(field_error(
            "principal_brl",
            "A baixa excede o saldo das despesas vinculadas.",
        ));
    }
    Ok(())
}

/// Amount already allocated to one expense by live (not reversed) settlements of this title.
async fn allocated_to_expense_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    title_id: i64,
    expense_id: i64,
) -> laravel::Result<i64> {
    let allocated = tx
        .query(
            "SELECT COALESCE(sum(a.amount_cents),0)::bigint
            FROM case_expense_settlement_allocations a
            JOIN finance_title_settlements s ON s.firm_id=a.firm_id AND s.id=a.settlement_id
            WHERE a.firm_id=$1 AND a.title_id=$2 AND a.expense_id=$3 AND s.reversed_by_entry_id IS NULL",
        )
        .bind(firm_id)
        .bind(title_id)
        .bind(expense_id)
        .scalar::<i64>()
        .await?
        .unwrap_or(0);
    Ok(allocated)
}

async fn insert_allocation_tx(
    tx: &mut Transaction<'_>,
    allocation: Allocation<'_>,
    expense_id: i64,
    amount_cents: i64,
) -> laravel::Result<()> {
    tx.query(
        "INSERT INTO case_expense_settlement_allocations(firm_id,settlement_id,expense_id,title_id,amount_cents,source)
            VALUES($1,$2,$3,$4,$5,$6)",
    )
    .bind(allocation.firm_id)
    .bind(allocation.settlement_id)
    .bind(expense_id)
    .bind(allocation.title_id)
    .bind(amount_cents)
    .bind(allocation.source)
    .insert()
    .await?;
    Ok(())
}

/// Keep expense state in the same transaction as #47 title cancellation, settlement and undo operations.
pub(crate) async fn sync_title_lifecycle_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    title_id: i64,
) -> laravel::Result<()> {
    let status = tx
        .query("SELECT status FROM finance_titles WHERE firm_id=$1 AND id=$2")
        .bind(firm_id)
        .bind(title_id)
        .scalar::<String>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if status == "cancelado" {
        release_cancelled_title_expenses_tx(tx, firm_id, title_id).await?;
        return reopen_refunded_expense_tx(tx, firm_id, UndoneRefund::DifferenceTitle(title_id)).await;
    }
    set_expense_state_tx(tx, true).await?;
    if status == "quitado" {
        tx.query("UPDATE case_expenses SET status='reembolsada',
            funding_state=CASE WHEN funding_state='adiantada_escritorio_pendente' THEN 'adiantada_escritorio_ja_reembolsada' ELSE funding_state END,
            updated_at=now()
            WHERE firm_id=$1 AND id IN (SELECT expense_id FROM case_expense_title_links WHERE firm_id=$1 AND title_id=$2 AND active)")
            .bind(firm_id).bind(title_id).update().await?;
    } else if status == "aberto" || status == "parcial" {
        tx.query("UPDATE case_expenses SET status='em_reembolso',
            funding_state=CASE WHEN funding_state='adiantada_escritorio_ja_reembolsada' THEN 'adiantada_escritorio_pendente' ELSE funding_state END,
            updated_at=now()
            WHERE firm_id=$1 AND id IN (SELECT expense_id FROM case_expense_title_links WHERE firm_id=$1 AND title_id=$2 AND active)")
            .bind(firm_id).bind(title_id).update().await?;
    }
    set_expense_state_tx(tx, false).await
}

/// A cancelled title unlinks its expenses and returns them to registered, with the link guard raised.
async fn release_cancelled_title_expenses_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    title_id: i64,
) -> laravel::Result<()> {
    tx.query("SET LOCAL actaz.case_expense_title_link='on'")
        .statement()
        .await?;
    tx.query("UPDATE case_expense_title_links SET active=FALSE WHERE firm_id=$1 AND title_id=$2 AND active")
        .bind(firm_id)
        .bind(title_id)
        .update()
        .await?;
    tx.query("SET LOCAL actaz.case_expense_title_link='off'")
        .statement()
        .await?;
    set_expense_state_tx(tx, true).await?;
    tx.query("UPDATE case_expenses SET status='registrada',
            funding_state=CASE WHEN funding_state='adiantada_escritorio_ja_reembolsada' THEN 'adiantada_escritorio_pendente' ELSE funding_state END,
            updated_at=now() WHERE firm_id=$1 AND id IN (SELECT expense_id FROM case_expense_title_links WHERE firm_id=$1 AND title_id=$2)")
        .bind(firm_id)
        .bind(title_id)
        .update()
        .await?;
    set_expense_state_tx(tx, false).await
}

/// What brings back a part of an expense that was paid in full.
#[derive(Clone, Copy)]
pub(crate) enum UndoneRefund {
    /// The entry of a refund of the other party was reversed.
    Entry(i64),
    /// The receivable of a difference was cancelled.
    DifferenceTitle(i64),
}

/// An expense that the other party had paid back in full waits for the client again when a part of it is owed. One that
/// a receivable or a statement holds keeps its state: `case_expense_difference_cents` says what is owed there.
pub(crate) async fn reopen_refunded_expense_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    undone: UndoneRefund,
) -> laravel::Result<()> {
    let (entry_id, title_id) = match undone {
        UndoneRefund::Entry(id) => (Some(id), None),
        UndoneRefund::DifferenceTitle(id) => (None, Some(id)),
    };
    set_expense_state_tx(tx, true).await?;
    tx.query(
        "UPDATE case_expenses e SET status='registrada',funding_state='adiantada_escritorio_pendente',updated_at=now()
         WHERE e.firm_id=$1 AND e.status='reembolsada' AND e.funding_state='adiantada_escritorio_ja_reembolsada'
           AND e.id IN (SELECT expense_id FROM case_expense_opponent_reimbursements WHERE firm_id=$1 AND firm_entry_id=$2
                 UNION SELECT expense_id FROM case_expense_differences WHERE firm_id=$1 AND title_id=$3)
           AND e.client_fund_statement_id IS NULL
           AND NOT EXISTS(SELECT 1 FROM case_expense_title_links l WHERE l.firm_id=e.firm_id AND l.expense_id=e.id AND l.active)
           AND case_expense_outstanding_cents(e.firm_id,e.id)>0",
    )
    .bind(firm_id)
    .bind(entry_id)
    .bind(title_id)
    .update()
    .await?;
    set_expense_state_tx(tx, false).await
}

/// Raises or lowers the guard that lets expense state change inside this transaction.
async fn set_expense_state_tx(tx: &mut Transaction<'_>, on: bool) -> laravel::Result<()> {
    let sql = if on {
        "SET LOCAL actaz.case_expense_state='on'"
    } else {
        "SET LOCAL actaz.case_expense_state='off'"
    };
    tx.query(sql).statement().await?;
    Ok(())
}

pub(crate) async fn settle_client_fund_expense_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    expense_id: i64,
) -> laravel::Result<()> {
    tx.query("SET LOCAL actaz.case_expense_state='on'").statement().await?;
    let changed=tx.query("UPDATE case_expenses SET status='reembolsada',funding_state='adiantada_escritorio_ja_reembolsada',updated_at=now()
        WHERE firm_id=$1 AND id=$2 AND status IN ('registrada','em_reembolso') AND funding_state='adiantada_escritorio_pendente'")
        .bind(firm_id).bind(expense_id).update().await?;
    tx.query("SET LOCAL actaz.case_expense_state='off'").statement().await?;
    if changed == 0 {
        return Err(laravel::abort(404));
    }
    Ok(())
}

pub(crate) async fn restore_client_fund_expense_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    expense_id: i64,
    previous_status: &str,
    previous_funding_state: &str,
) -> laravel::Result<()> {
    if !matches!(previous_status, "registrada" | "em_reembolso")
        || previous_funding_state != "adiantada_escritorio_pendente"
    {
        return Err(laravel::abort(500));
    }
    tx.query("SET LOCAL actaz.case_expense_state='on'").statement().await?;
    let changed = tx
        .query(
            "UPDATE case_expenses SET status=$1,funding_state=$2,updated_at=now()
        WHERE firm_id=$3 AND id=$4 AND status='reembolsada' AND funding_state='adiantada_escritorio_ja_reembolsada'",
        )
        .bind(previous_status)
        .bind(previous_funding_state)
        .bind(firm_id)
        .bind(expense_id)
        .update()
        .await?;
    tx.query("SET LOCAL actaz.case_expense_state='off'").statement().await?;
    if changed == 0 {
        return Err(laravel::abort(404));
    }
    Ok(())
}
