use laravel::db::{self, query};
use laravel::time::ToSpan;
use laravel::time::civil::Date;
use serde_json::json;

use super::create::{LockedRow, check_open, check_revision, is_active_member, lock, log_event};
use super::dates::occurrence_due_on;
use super::{SUBJECT_TYPE, invalid};
use crate::models::document_obligation::{
    MAX_SNOOZE_DAYS, MAX_SNOOZES, RECURRENCE_NONE, STATUS_ABERTA, STATUS_CANCELADA, STATUS_CUMPRIDA, STATUS_RENOVADA,
};
use crate::models::record_activity;
use crate::services::follow_ups::sao_paulo_date;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Closing {
    Cumprida,
    Renovada,
    Cancelada,
}

impl Closing {
    fn status(self) -> &'static str {
        match self {
            Closing::Cumprida => STATUS_CUMPRIDA,
            Closing::Renovada => STATUS_RENOVADA,
            Closing::Cancelada => STATUS_CANCELADA,
        }
    }
}

/// Closes an open obligation (cumprida, renovada or cancelada) under the row lock, after the revision check.
/// Renovada also creates the next occurrence: the next recurrence date, or `next_due_on` for a one-off obligation.
/// Returns the id of the created successor, if any.
pub async fn close(
    firm_id: i64,
    actor_user_id: i64,
    id: i64,
    revision: i64,
    closing: Closing,
    reason: Option<&str>,
    next_due_on: Option<Date>,
) -> laravel::Result<Option<i64>> {
    let reason = reason.map(str::trim).filter(|value| !value.is_empty());
    if closing == Closing::Cancelada && reason.is_none() {
        return Err(invalid("reason", "Informe o motivo do cancelamento."));
    }
    let status = closing.status();
    db::transaction(async |_| {
        let row = lock(firm_id, id).await?;
        check_revision(&row, revision)?;
        check_open(&row)?;
        mark_closed(firm_id, actor_user_id, id, status, reason).await?;

        if closing != Closing::Renovada {
            return Ok(None);
        }
        let successor = successor_of(&row, next_due_on)?;
        let Some((series_start, index, due)) = successor else {
            return Err(invalid("next_due_on", "Informe a nova data de vencimento."));
        };
        let new_id = insert_successor(firm_id, actor_user_id, id, due, series_start, index).await?;
        log_renewal(firm_id, actor_user_id, id, new_id, status).await?;
        Ok(Some(new_id))
    })
    .await
}

async fn mark_closed(
    firm_id: i64,
    actor_user_id: i64,
    id: i64,
    status: &'static str,
    reason: Option<&str>,
) -> laravel::Result<()> {
    query!(
        "UPDATE document_obligations
            SET status = {status}, closed_at = now(), closed_by_user_id = {actor_user_id},
                updated_by_user_id = {actor_user_id}, revision = revision + 1, updated_at = now()
            WHERE firm_id = {firm_id} AND id = {id}"
    )
    .update()
    .await?;
    log_event(
        firm_id,
        id,
        status,
        Some(STATUS_ABERTA),
        Some(status),
        actor_user_id,
        reason,
    )
    .await?;
    record_activity(
        Some(firm_id),
        Some(actor_user_id),
        &format!("document_obligation.{status}"),
        Some(SUBJECT_TYPE),
        Some(id),
        json!({ "to_status": status }),
    )
    .await?;
    Ok(())
}

/// Inserts the next occurrence as a copy of the closed row `id`, and returns its id.
async fn insert_successor(
    firm_id: i64,
    actor_user_id: i64,
    id: i64,
    due: Date,
    series_start: Date,
    index: i32,
) -> laravel::Result<i64> {
    query!(
        "INSERT INTO document_obligations
            (firm_id, kind, title_encrypted, notes_encrypted, legal_case_id, contact_id, vault_document_id,
             due_on, series_start_on, occurrence_index, recurrence_kind, recurrence_interval_days,
             recurrence_ends_on, lead_days, responsible_user_id, status, renewed_from_id,
             created_by_user_id, updated_by_user_id)
            SELECT firm_id, kind, title_encrypted, notes_encrypted, legal_case_id, contact_id,
                vault_document_id, {due}::date, {series_start}::date, {index}::integer, recurrence_kind,
                recurrence_interval_days, recurrence_ends_on, lead_days, responsible_user_id, {STATUS_ABERTA},
                id, {actor_user_id}::bigint, {actor_user_id}::bigint
            FROM document_obligations WHERE firm_id = {firm_id} AND id = {id}
            RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .ok_or_else(|| laravel::abort(500))
}

/// Logs the successor's creation and the renewal on the closed row, then records the activity.
async fn log_renewal(
    firm_id: i64,
    actor_user_id: i64,
    id: i64,
    new_id: i64,
    status: &'static str,
) -> laravel::Result<()> {
    log_event(
        firm_id,
        new_id,
        "created",
        None,
        Some(STATUS_ABERTA),
        actor_user_id,
        None,
    )
    .await?;
    log_event(
        firm_id,
        id,
        "renewed_to",
        Some(status),
        Some(status),
        actor_user_id,
        None,
    )
    .await?;
    record_activity(
        Some(firm_id),
        Some(actor_user_id),
        "document_obligation.renewed",
        Some(SUBJECT_TYPE),
        Some(new_id),
        json!({ "renewed_from_id": id }),
    )
    .await?;
    Ok(())
}

/// `(series_start, occurrence_index, due_on)` of the next occurrence of a closed row, or `None` when it has none.
fn successor_of(row: &LockedRow, next_due_on: Option<Date>) -> laravel::Result<Option<(Date, i32, Date)>> {
    if row.recurrence_kind == RECURRENCE_NONE {
        return Ok(next_due_on.map(|due| (due, 0, due)));
    }
    let index = row.occurrence_index + 1;
    let due = occurrence_due_on(
        row.series_start_on,
        &row.recurrence_kind,
        row.recurrence_interval_days,
        index,
        row.recurrence_ends_on,
    );
    match due {
        Some(due) => Ok(Some((row.series_start_on, index, due))),
        // Past the recurrence end: the series is finished, so there is no successor.
        None if row.recurrence_ends_on.is_some() => Ok(None),
        None => Err(laravel::abort(500)),
    }
}

/// Snoozes the alerts of an open obligation until `until` (bounded by ADR 0067). Requires a reason.
pub async fn snooze(
    firm_id: i64,
    actor_user_id: i64,
    id: i64,
    revision: i64,
    until: Date,
    reason: &str,
) -> laravel::Result<()> {
    let reason = reason.trim();
    if reason.is_empty() || reason.chars().count() > 255 {
        return Err(invalid(
            "reason",
            "Informe o motivo do adiamento, com até 255 caracteres.",
        ));
    }
    let today = sao_paulo_date(laravel::now().timestamp())?;
    let latest = today
        .checked_add(MAX_SNOOZE_DAYS.days())
        .map_err(|_| laravel::abort(500))?;
    if until <= today || until > latest {
        return Err(invalid("snoozed_until", "O adiamento deve ser de 1 a 14 dias."));
    }
    db::transaction(async |_| apply_snooze(firm_id, actor_user_id, id, revision, until, reason).await).await
}

async fn apply_snooze(
    firm_id: i64,
    actor_user_id: i64,
    id: i64,
    revision: i64,
    until: Date,
    reason: &str,
) -> laravel::Result<()> {
    let row = lock(firm_id, id).await?;
    check_revision(&row, revision)?;
    check_open(&row)?;
    if row.snooze_count >= MAX_SNOOZES {
        return Err(invalid(
            "snoozed_until",
            "Este vencimento já foi adiado o número máximo de vezes.",
        ));
    }
    query!(
        "UPDATE document_obligations
            SET snoozed_until = {until}, snooze_count = snooze_count + 1, updated_by_user_id = {actor_user_id},
                revision = revision + 1, updated_at = now()
            WHERE firm_id = {firm_id} AND id = {id}"
    )
    .update()
    .await?;
    log_event(firm_id, id, "snoozed", None, None, actor_user_id, Some(reason)).await?;
    record_activity(
        Some(firm_id),
        Some(actor_user_id),
        "document_obligation.snoozed",
        Some(SUBJECT_TYPE),
        Some(id),
        json!({ "snoozed_until": until.to_string() }),
    )
    .await?;
    Ok(())
}

/// Moves the responsibility to another active member of the firm (stale-tab guarded).
pub async fn reassign(
    firm_id: i64,
    actor_user_id: i64,
    id: i64,
    revision: i64,
    responsible_user_id: i64,
) -> laravel::Result<()> {
    if !is_active_member(firm_id, responsible_user_id).await? {
        return Err(invalid("responsible_user_id", "Escolha um membro ativo do escritório."));
    }
    db::transaction(async |_| {
        let row = lock(firm_id, id).await?;
        check_revision(&row, revision)?;
        check_open(&row)?;
        query!(
            "UPDATE document_obligations
                SET responsible_user_id = {responsible_user_id}, updated_by_user_id = {actor_user_id},
                    revision = revision + 1, updated_at = now()
                WHERE firm_id = {firm_id} AND id = {id}"
        )
        .update()
        .await?;
        log_event(firm_id, id, "reassigned", None, None, actor_user_id, None).await?;
        record_activity(
            Some(firm_id),
            Some(actor_user_id),
            "document_obligation.reassigned",
            Some(SUBJECT_TYPE),
            Some(id),
            json!({ "responsible_user_id": responsible_user_id }),
        )
        .await?;
        Ok::<_, laravel::Error>(())
    })
    .await
}
