use super::*;

fn validate_reversal(input: &NewReversal<'_>) -> laravel::Result<()> {
    if input.reversed_on.parse::<Date>().is_err()
        || input.reason.trim().is_empty()
        || input.reason.chars().count() > 240
    {
        return Err(field_error(
            "reason",
            "Informe uma justificativa e uma data válidas para o estorno.",
        ));
    }
    Ok(())
}

async fn ensure_day_open_tx(tx: &mut Transaction<'_>, firm_id: i64, input: &NewReversal<'_>) -> laravel::Result<()> {
    finance::ensure_open_for_client_money_tx(tx, firm_id, ("reversed_on", input.reversed_on), "no motivo").await
}

pub async fn reverse_statement(firm_id: i64, statement_id: i64, input: NewReversal<'_>) -> laravel::Result<()> {
    validate_reversal(&input)?;
    let encrypted_reason = crypt::encrypt_string(input.reason.trim())?;
    db::transaction(async |tx| {
        lock_firm(tx, firm_id).await?;
        ensure_day_open_tx(tx, firm_id, &input).await?;
        tx.query("SELECT contact_id FROM client_fund_statements WHERE firm_id=$1 AND id=$2 FOR UPDATE")
            .bind(firm_id).bind(statement_id).scalar::<i64>().await?.ok_or_else(|| laravel::abort(404))?;
        if tx.query("SELECT EXISTS(SELECT 1 FROM client_fund_statement_reversals WHERE firm_id=$1 AND statement_id=$2)")
            .bind(firm_id).bind(statement_id).scalar::<bool>().await?.unwrap_or(false) {
            return Err(field_error("statement_id", "Esta prestação de contas já foi estornada."));
        }
        let reversal_id = tx.query("INSERT INTO client_fund_statement_reversals(firm_id,statement_id,reversed_on,reason_encrypted,created_by)
            VALUES($1,$2,$3::date,$4,$5) RETURNING id")
            .bind(firm_id).bind(statement_id).bind(input.reversed_on).bind(encrypted_reason).bind(input.created_by)
            .insert_returning_id().await?.ok_or_else(|| laravel::abort(500))?;
        let title_settlements = statement_settlement_ids_tx(tx, firm_id, statement_id).await?;
        let entry_ids = statement_entry_ids_tx(tx, firm_id, statement_id).await?;
        tx.query("SET LOCAL actaz.client_fund_reversal = 'on'").statement().await?;
        undo_statement_postings_tx(tx, firm_id, &input, entry_ids, title_settlements).await?;
        restore_standalone_expenses_tx(tx, firm_id, statement_id).await?;
        tx.query("SET LOCAL actaz.client_fund_reversal = 'off'").statement().await?;
        audit(tx, firm_id, input.audit_user_id, "finance.client_fund.statement.reversed", "ClientFundStatement", statement_id,
            json!({"kind":"prestacao_contas_reversed","reversal_id":reversal_id})).await
    }).await
}

/// Title settlements the statement created (fee titles and expense reimbursement titles) that are still in force.
async fn statement_settlement_ids_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    statement_id: i64,
) -> laravel::Result<Vec<i64>> {
    let rows = tx
        .query(
            "SELECT DISTINCT s.id FROM finance_title_settlements s
        JOIN client_fund_statement_expenses e ON e.firm_id=s.firm_id AND e.entry_id=s.entry_id
        WHERE s.firm_id=$1 AND e.statement_id=$2 AND s.reversed_by_entry_id IS NULL
        UNION SELECT s.id FROM finance_title_settlements s JOIN client_fund_statement_fee_settlements f
          ON f.firm_id=s.firm_id AND f.settlement_id=s.id
        WHERE s.firm_id=$1 AND f.statement_id=$2 AND s.reversed_by_entry_id IS NULL ORDER BY id",
        )
        .bind(firm_id)
        .bind(statement_id)
        .select_as::<(i64,)>()
        .await?;
    Ok(rows.into_iter().map(|row| row.0).collect())
}

/// Ledger entries the statement posted directly, sorted and unique.
async fn statement_entry_ids_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    statement_id: i64,
) -> laravel::Result<Vec<i64>> {
    let rows = tx.query("SELECT payout_entry_id FROM client_fund_statement_items WHERE firm_id=$1 AND statement_id=$2 AND payout_entry_id IS NOT NULL
        UNION SELECT fee_entry_id FROM client_fund_statement_items WHERE firm_id=$1 AND statement_id=$2 AND fee_entry_id IS NOT NULL
        UNION SELECT fee_liability_entry_id FROM client_fund_statement_items WHERE firm_id=$1 AND statement_id=$2 AND fee_liability_entry_id IS NOT NULL
        UNION SELECT expense_liability_entry_id FROM client_fund_statement_items WHERE firm_id=$1 AND statement_id=$2 AND expense_liability_entry_id IS NOT NULL
        UNION SELECT tax_liability_entry_id FROM client_fund_statement_items WHERE firm_id=$1 AND statement_id=$2 AND tax_liability_entry_id IS NOT NULL
        UNION SELECT e.entry_id FROM client_fund_statement_expenses e WHERE e.firm_id=$1 AND e.statement_id=$2
          AND NOT EXISTS(SELECT 1 FROM finance_title_settlements s WHERE s.firm_id=e.firm_id AND s.entry_id=e.entry_id)")
        .bind(firm_id).bind(statement_id).select_as::<(i64,)>().await?;
    let mut entry_ids = rows.into_iter().map(|row| row.0).collect::<Vec<_>>();
    entry_ids.sort_unstable();
    entry_ids.dedup();
    Ok(entry_ids)
}

async fn undo_statement_postings_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    input: &NewReversal<'_>,
    entry_ids: Vec<i64>,
    title_settlements: Vec<i64>,
) -> laravel::Result<()> {
    for entry_id in entry_ids {
        finance::reverse_entry_tx_with_text(
            tx,
            firm_id,
            entry_id,
            finance::ReverseEntryText {
                reason: input.reason.trim(),
                description: "Estorno de prestação de contas de valores de terceiros",
            },
            input.created_by,
            input.audit_user_id,
            input.reversed_on,
        )
        .await?;
    }
    for settlement_id in title_settlements {
        finance::undo_title_settlement_tx(
            tx,
            firm_id,
            settlement_id,
            input.created_by,
            input.audit_user_id,
            input.reversed_on,
        )
        .await?;
    }
    Ok(())
}

/// Expenses reimbursed without a title go back to their state before the statement.
async fn restore_standalone_expenses_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    statement_id: i64,
) -> laravel::Result<()> {
    let standalone_expenses = tx.query("SELECT e.expense_id,e.previous_status,e.previous_funding_state
        FROM client_fund_statement_expenses e WHERE e.firm_id=$1 AND e.statement_id=$2
          AND NOT EXISTS(SELECT 1 FROM finance_title_settlements s WHERE s.firm_id=e.firm_id AND s.entry_id=e.entry_id)")
        .bind(firm_id).bind(statement_id).select_as::<(i64,String,String)>().await?;
    for (expense_id, previous_status, previous_funding_state) in standalone_expenses {
        case_expenses::restore_client_fund_expense_tx(
            tx,
            firm_id,
            expense_id,
            &previous_status,
            &previous_funding_state,
        )
        .await?;
    }
    Ok(())
}

pub async fn reverse_receipt(firm_id: i64, receipt_id: i64, input: NewReversal<'_>) -> laravel::Result<()> {
    validate_reversal(&input)?;
    let encrypted_reason = crypt::encrypt_string(input.reason.trim())?;
    db::transaction(async |tx| {
        lock_firm(tx, firm_id).await?;
        ensure_day_open_tx(tx, firm_id, &input).await?;
        let entry_id = reversible_receipt_entry_tx(tx, firm_id, receipt_id).await?;
        tx.query("SET LOCAL actaz.client_fund_reversal = 'on'").statement().await?;
        finance::reverse_entry_tx_with_text(tx, firm_id, entry_id, finance::ReverseEntryText {
            reason: input.reason.trim(), description: "Estorno de recebimento de valores de terceiros",
        }, input.created_by, input.audit_user_id, input.reversed_on).await?;
        tx.query("SET LOCAL actaz.client_fund_reversal = 'off'").statement().await?;
        tx.query("INSERT INTO client_fund_receipt_reversals(firm_id,receipt_id,reversal_entry_id,reversed_on,reason_encrypted,created_by)
            SELECT $1,$2,e.id,$3::date,$4::text,$5 FROM finance_entries e WHERE e.firm_id=$1 AND e.reverses_entry_id=$6")
            .bind(firm_id).bind(receipt_id).bind(input.reversed_on).bind(encrypted_reason).bind(input.created_by).bind(entry_id)
            .insert().await?;
        audit(tx, firm_id, input.audit_user_id, "finance.client_fund.receipt.reversed", "ClientFundReceipt", receipt_id,
            json!({"kind":"receipt_reversed"})).await
    }).await
}

/// Locks the receipt; it must not be reversed yet nor allocated to a live statement. Returns its ledger entry.
async fn reversible_receipt_entry_tx(tx: &mut Transaction<'_>, firm_id: i64, receipt_id: i64) -> laravel::Result<i64> {
    let receipt = tx
        .query("SELECT entry_id,contact_id FROM client_fund_receipts WHERE firm_id=$1 AND id=$2 FOR UPDATE")
        .bind(firm_id)
        .bind(receipt_id)
        .select_one_as::<(i64, i64)>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    if tx
        .query("SELECT EXISTS(SELECT 1 FROM client_fund_receipt_reversals WHERE firm_id=$1 AND receipt_id=$2)")
        .bind(firm_id)
        .bind(receipt_id)
        .scalar::<bool>()
        .await?
        .unwrap_or(false)
    {
        return Err(field_error("receipt_id", "Este recibo já foi estornado."));
    }
    let allocated = tx.query("SELECT COALESCE(sum(i.gross_cents),0) FROM client_fund_statement_items i
        JOIN client_fund_statements s ON s.firm_id=i.firm_id AND s.id=i.statement_id
        WHERE i.firm_id=$1 AND i.receipt_id=$2
          AND NOT EXISTS(SELECT 1 FROM client_fund_statement_reversals sr WHERE sr.firm_id=s.firm_id AND sr.statement_id=s.id)")
        .bind(firm_id).bind(receipt_id).scalar::<i64>().await?.unwrap_or(0);
    if allocated > 0 {
        return Err(field_error(
            "receipt_id",
            "Estorne primeiro as prestações de contas vinculadas a este recibo.",
        ));
    }
    Ok(receipt.0)
}
