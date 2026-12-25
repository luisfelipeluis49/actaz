//! Closing a month of the finance module (#519, ADR 0100). A closed month is read-only for everybody; only an
//! administrator reopens it, with a reason. The triggers of `finance_month_closures` refuse every other write.

use laravel::crypt::{self, Encrypted};
use laravel::db::{self, Transaction};
use laravel::time::civil::Date;
use serde_json::json;

use crate::models::record_activity;
use crate::services::{finance, taxes};

mod overview;

pub use overview::{Closing, Estimate, MonthReview, MonthRow, history, months, review};

pub const SUBJECT: &str = "FinanceMonthClosure";
const MAX_REASON: usize = 500;

/// Closes the month with the figures that the person saw. `expected` is [`MonthReview::digest`].
pub async fn close(firm_id: i64, user_id: i64, month: Date, expected: &str) -> laravel::Result<i64> {
    ensure_ended(month)?;
    let has_estimate = overview::has_estimate(firm_id).await?;
    if has_estimate {
        // Makes the profile when the firm has none yet; the transaction below locks it.
        taxes::profile(firm_id).await?;
    }
    db::transaction(async |tx| {
        lock_firm_tx(tx, firm_id).await?;
        let day = month.to_string();
        if finance::is_closed_tx(tx, firm_id, &day).await? {
            return Err(taxes::invalid("month", "Este mês já está fechado."));
        }
        lock_profile_tx(tx, firm_id).await?;
        let figures = overview::figures(firm_id, month).await?;
        if figures.digest() != expected {
            return Err(taxes::invalid(
                "month",
                "Os valores mudaram desde que você abriu a página. Confira os novos valores e feche de novo.",
            ));
        }
        store_closing_tx(tx, firm_id, user_id, (&day, &figures)).await
    })
    .await
}

fn ensure_ended(month: Date) -> laravel::Result<()> {
    if month >= taxes::current_month()? {
        return Err(taxes::invalid(
            "month",
            "O mês ainda não terminou. Só é possível fechar meses já encerrados.",
        ));
    }
    Ok(())
}

/// Every write of the finance module holds the firm with at least `FOR KEY SHARE`, so it is over before the figures of
/// the closing are read, or it waits and then sees the closing.
async fn lock_firm_tx(tx: &mut Transaction<'_>, firm_id: i64) -> laravel::Result<()> {
    tx.query("SELECT id FROM firms WHERE id = $1 FOR UPDATE")
        .bind(firm_id)
        .select_one_as::<(i64,)>()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    Ok(())
}

async fn lock_profile_tx(tx: &mut Transaction<'_>, firm_id: i64) -> laravel::Result<()> {
    tx.query("SELECT firm_id FROM firm_tax_profiles WHERE firm_id = $1 FOR UPDATE")
        .bind(firm_id)
        .select_as::<(i64,)>()
        .await?;
    Ok(())
}

/// A calculated estimate becomes the "conferido" snapshot of the month. One that ActaZ does not calculate has no amounts
/// to confirm, and is kept on the closing.
async fn store_closing_tx(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    user_id: i64,
    (month, figures): (&str, &overview::Figures),
) -> laravel::Result<i64> {
    let (mut confirmation_id, mut computed) = (None, None);
    if let Some(computation) = &figures.computation {
        if computation.not_calculated.is_none() {
            confirmation_id = Some(taxes::confirm_closing_tx(tx, firm_id, user_id, month, computation).await?);
        } else {
            computed = Some(serde_json::to_string(computation).map_err(|_| laravel::abort(500))?);
        }
    }
    let split = figures.payer_split.as_ref().map(serde_json::to_string).transpose();
    let split = split.map_err(|_| laravel::abort(500))?;
    let result = &figures.result;
    let id = tx
        .query(
            "INSERT INTO finance_month_closures (firm_id, month, recognition, income_cents, expense_cents,
                 tax_confirmation_id, computed, payer_split, closed_by_user_id, closed_at)
             VALUES ($1, $2::date, $3, $4::bigint, $5::bigint, $6, $7::jsonb, $8::jsonb, $9, $10) RETURNING id",
        )
        .bind(firm_id)
        .bind(month)
        .bind(&result.recognition)
        .bind(stored_cents(&result.income_cents)?)
        .bind(stored_cents(&result.expense_cents)?)
        .bind(confirmation_id)
        .bind(computed)
        .bind(split)
        .bind(user_id)
        .bind(laravel::now().timestamp())
        .insert_returning_id()
        .await?
        .ok_or_else(|| laravel::abort(500))?;
    record(firm_id, user_id, "finance.month.closed", id, month).await?;
    Ok(id)
}

fn stored_cents(value: &str) -> laravel::Result<i64> {
    value.parse().map_err(|_| laravel::abort(500))
}

/// Opens a closed month again. The caller has checked that the user is an administrator of the firm.
pub async fn reopen(firm_id: i64, user_id: i64, month: Date, reason: &str) -> laravel::Result<()> {
    let reason = reason.trim();
    if reason.is_empty() || reason.chars().count() > MAX_REASON {
        return Err(taxes::invalid(
            "reason",
            "Informe o motivo da reabertura (até 500 caracteres).",
        ));
    }
    let encrypted = crypt::encrypt_string(reason)?;
    let day = month.to_string();
    db::transaction(async |tx| {
        lock_firm_tx(tx, firm_id).await?;
        let id = tx
            .query("SELECT id FROM finance_month_closures WHERE firm_id = $1 AND month = $2::date AND reopened_at IS NULL FOR UPDATE")
            .bind(firm_id)
            .bind(&day)
            .scalar::<i64>()
            .await?
            .ok_or_else(|| taxes::invalid("month", "Este mês não está fechado."))?;
        tx.query(
            "UPDATE finance_month_closures SET reopened_by_user_id = $1, reopened_at = $2, reopen_reason_encrypted = $3
             WHERE firm_id = $4 AND id = $5",
        )
        .bind(user_id)
        .bind(laravel::now().timestamp())
        .bind(encrypted)
        .bind(firm_id)
        .bind(id)
        .update()
        .await?;
        record(firm_id, user_id, "finance.month.reopened", id, &day).await
    })
    .await
}

/// The reason stays on the closing, encrypted; the log says who, what and when.
async fn record(firm_id: i64, user_id: i64, action: &str, id: i64, month: &str) -> laravel::Result<()> {
    let metadata = json!({"period": month.get(..7)});
    record_activity(Some(firm_id), Some(user_id), action, Some(SUBJECT), Some(id), metadata).await?;
    Ok(())
}

/// Member removal: a pseudonym takes the place of who closed or reopened.
pub async fn pseudonymize_member_in(firm_id: i64, user_id: i64, pseudonym: &str) -> laravel::Result<()> {
    db::query!(
        "UPDATE finance_month_closures SET closed_by_user_id = NULL, closed_by_pseudonym = {pseudonym}
         WHERE firm_id = {firm_id} AND closed_by_user_id = {user_id}"
    )
    .update()
    .await?;
    db::query!(
        "UPDATE finance_month_closures SET reopened_by_user_id = NULL, reopened_by_pseudonym = {pseudonym}
         WHERE firm_id = {firm_id} AND reopened_by_user_id = {user_id}"
    )
    .update()
    .await?;
    Ok(())
}

/// Encrypts the reasons again with the current key (`sealed:rotate-keys`).
pub async fn rotate_encrypted_fields() -> laravel::Result<u64> {
    db::transaction(async |tx| {
        tx.query("SET LOCAL actaz.month_closure_rotation = 'on'")
            .statement()
            .await?;
        let rows = tx
            .query(
                "SELECT id, reopen_reason_encrypted FROM finance_month_closures
                 WHERE reopen_reason_encrypted IS NOT NULL ORDER BY id FOR UPDATE",
            )
            .select_as::<(i64, Encrypted<String>)>()
            .await?;
        let mut count = 0;
        for (id, reason) in rows.into_iter().filter(|(_, reason)| reason.uses_previous_key()) {
            tx.query("UPDATE finance_month_closures SET reopen_reason_encrypted = $1 WHERE id = $2")
                .bind(crypt::encrypt_string(reason.as_str())?)
                .bind(id)
                .update()
                .await?;
            count += 1;
        }
        Ok(count)
    })
    .await
}
