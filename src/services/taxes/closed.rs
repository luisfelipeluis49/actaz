//! The estimate of a closed month (#519, ADR 0100): what was stored when the month was closed, never a new calculation.

use laravel::db::{self, Transaction};
use laravel::time::civil::Date;

use super::confirmations::{insert_confirmation_tx, latest_snapshot_tx, record_confirmed};
use super::{TaxComputation, compute};

/// The estimate that a page shows, and whether it is the stored one of a closed month.
pub struct Estimate {
    /// `None` for a month that was closed while no estimate applied to the firm.
    pub computation: Option<TaxComputation>,
    pub stored: bool,
}

pub async fn estimate(firm_id: i64, month: Date) -> laravel::Result<Estimate> {
    if let Some(stored) = stored_estimate(firm_id, month).await? {
        return Ok(stored);
    }
    Ok(Estimate {
        computation: Some(compute(firm_id, month).await?),
        stored: false,
    })
}

/// `None` while the month is open.
pub(crate) async fn stored_estimate(firm_id: i64, month: Date) -> laravel::Result<Option<Estimate>> {
    let month = month.to_string();
    let closing = db::query!(
        "SELECT COALESCE(c.computed, t.computed)::text FROM finance_month_closures c
         LEFT JOIN tax_period_confirmations t ON t.firm_id = c.firm_id AND t.id = c.tax_confirmation_id
         WHERE c.firm_id = {firm_id} AND c.month = {month}::date AND c.reopened_at IS NULL"
    )
    .select_one_as::<(Option<String>,)>()
    .await?;
    let Some((computed,)) = closing else { return Ok(None) };
    let computation = computed
        .map(|text| serde_json::from_str(&text).map_err(|_| laravel::abort(500)))
        .transpose()?;
    Ok(Some(Estimate {
        computation,
        stored: true,
    }))
}

/// Closing confirms the estimate: the last snapshot when its values are the same, and otherwise a new one.
pub(crate) async fn confirm_closing_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    user_id: i64,
    month: &str,
    computation: &TaxComputation,
) -> laravel::Result<i64> {
    let latest = latest_snapshot_tx(tx, firm_id, month).await?;
    if let Some(same) = latest.as_ref().filter(|row| row.sha256 == computation.digest()) {
        return Ok(same.id);
    }
    let sequence = latest.map_or(1, |row| row.sequence + 1);
    let id = insert_confirmation_tx(tx, firm_id, user_id, month, sequence, computation).await?;
    record_confirmed(firm_id, user_id, id, &computation.period, sequence).await?;
    Ok(id)
}
