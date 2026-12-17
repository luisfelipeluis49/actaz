use laravel::db::Transaction;

use super::helpers::field_error;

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
    let shares = tx
        .query(
            "SELECT l.expense_id,l.allocation_cents,e.incurred_on::text
        FROM case_expense_title_links l JOIN case_expenses e ON e.firm_id=l.firm_id AND e.id=l.expense_id
        WHERE l.firm_id=$1 AND l.title_id=$2 AND l.active ORDER BY e.incurred_on,e.id",
        )
        .bind(firm_id)
        .bind(title_id)
        .select_as::<(i64, i64, String)>()
        .await?;
    if shares.is_empty() {
        return Ok(());
    }
    if source == "opposing_party" {
        let expense_id = opposing_expense_id.ok_or_else(|| laravel::abort(500))?;
        let allocation_cents = shares
            .iter()
            .find(|share| share.0 == expense_id)
            .map(|share| share.1)
            .ok_or_else(|| field_error("expense_id", "A despesa não pertence ao título de reembolso."))?;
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
        let remaining = allocation_cents.saturating_sub(allocated);
        if principal_cents > remaining {
            return Err(field_error(
                "principal_brl",
                "A baixa excede o saldo da despesa vinculada.",
            ));
        }
        tx.query("INSERT INTO case_expense_settlement_allocations(firm_id,settlement_id,expense_id,title_id,amount_cents,source)
            VALUES($1,$2,$3,$4,$5,$6)")
            .bind(firm_id)
            .bind(settlement_id)
            .bind(expense_id)
            .bind(title_id)
            .bind(principal_cents)
            .bind(source)
            .insert()
            .await?;
        return Ok(());
    }
    let mut remaining = principal_cents;
    for (expense_id, allocation_cents, _) in shares {
        if remaining == 0 {
            break;
        }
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
        let share_left = allocation_cents.saturating_sub(allocated);
        let amount = remaining.min(share_left);
        if amount > 0 {
            tx.query("INSERT INTO case_expense_settlement_allocations(firm_id,settlement_id,expense_id,title_id,amount_cents,source)
                VALUES($1,$2,$3,$4,$5,$6)")
                .bind(firm_id).bind(settlement_id).bind(expense_id).bind(title_id).bind(amount).bind(source).insert().await?;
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
        tx.query("SET LOCAL actaz.case_expense_state='on'").statement().await?;
        tx.query("UPDATE case_expenses SET status='registrada',
            funding_state=CASE WHEN funding_state='adiantada_escritorio_ja_reembolsada' THEN 'adiantada_escritorio_pendente' ELSE funding_state END,
            updated_at=now() WHERE firm_id=$1 AND id IN (SELECT expense_id FROM case_expense_title_links WHERE firm_id=$1 AND title_id=$2)")
            .bind(firm_id).bind(title_id).update().await?;
        tx.query("SET LOCAL actaz.case_expense_state='off'").statement().await?;
        return Ok(());
    }
    tx.query("SET LOCAL actaz.case_expense_state='on'").statement().await?;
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
    tx.query("SET LOCAL actaz.case_expense_state='off'").statement().await?;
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
