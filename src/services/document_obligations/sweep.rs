use laravel::db::{self, query};
use laravel::time::civil::Date;
use laravel::time::{Timestamp, ToSpan};

use super::create::is_active_member;
use super::dates::{alert_body, alert_slot, days_between, kind_label, parse_lead_days};
use super::views::document_visible_to;
use super::{MAX_LEAD_DAYS, NOTIFICATION_KIND, SWEEP_LOCK_KEY};
use crate::models::{Firm, LegalCase, User};
use crate::services::follow_ups::sao_paulo_date;

// ---------------------------------------------------------------------------------------------------------------------
// Daily sweep
// ---------------------------------------------------------------------------------------------------------------------

#[derive(Default, Debug)]
pub struct SweepReport {
    pub claimed: u32,
    pub notified: u32,
}

#[derive(laravel::db::FromRow)]
struct Candidate {
    id: i64,
}

/// Creates the due alerts of every firm. Idempotent: each (obligation, due date, slot) is claimed once. Concurrent
/// workers share the advisory lock; a retry finds the claim and sends nothing.
pub async fn sweep(now: Timestamp) -> laravel::Result<SweepReport> {
    let mut lock = db::default_connection()?.outside_transaction().begin().await?;
    let acquired = lock
        .query("SELECT pg_try_advisory_xact_lock($1)")
        .bind(SWEEP_LOCK_KEY)
        .scalar::<bool>()
        .await?
        .ok_or_else(|| laravel::abort(500))?;
    let mut report = SweepReport::default();
    if !acquired {
        lock.commit().await?;
        return Ok(report);
    }
    let today = sao_paulo_date(now)?;
    for firm in Firm::query().order_by(Firm::id.asc()).get().await? {
        Box::pin(sweep_firm(firm.id, today, &mut report)).await?;
    }
    lock.commit().await?;
    Ok(report)
}

async fn sweep_firm(firm_id: i64, today: Date, report: &mut SweepReport) -> laravel::Result<()> {
    // Only obligations that could alert today: due within the longest lead time, or already overdue.
    let horizon = today
        .checked_add(MAX_LEAD_DAYS.days())
        .map_err(|_| laravel::abort(500))?;
    let candidates = query!(
        "SELECT id FROM document_obligations
            WHERE firm_id = {firm_id} AND status = 'aberta' AND due_on <= {horizon}
                AND (snoozed_until IS NULL OR snoozed_until <= {today})
            ORDER BY id"
    )
    .select_as::<Candidate>()
    .await?;
    for candidate in candidates {
        let outcome = Box::pin(db::transaction(async |_| process(firm_id, candidate.id, today).await)).await?;
        if let Some((claimed, notified)) = outcome {
            report.claimed += u32::from(claimed);
            report.notified += notified;
        }
    }
    Ok(())
}

#[derive(laravel::db::FromRow)]
struct DueRow {
    kind: String,
    due_on: Date,
    lead_days: String,
    responsible_user_id: Option<i64>,
    legal_case_id: Option<i64>,
    vault_document_id: Option<i64>,
}

/// Claims the current slot of one obligation and notifies its recipients, all in the caller's transaction.
/// Returns `Some((claimed, notified_count))`, or `None` when nothing is due.
async fn process(firm_id: i64, id: i64, today: Date) -> laravel::Result<Option<(bool, u32)>> {
    let Some(row) = load_due_row(firm_id, id, today).await? else {
        return Ok(None);
    };
    let due_on = row.due_on;
    let leads = parse_lead_days(&row.lead_days).unwrap_or_default();
    let Some(slot) = alert_slot(row.due_on, today, &leads) else {
        return Ok(None);
    };
    if !claim_alert_slot(firm_id, id, due_on, slot).await? {
        return Ok(None);
    }

    let days_until = days_between(today, due_on);
    let recipients = recipients_for(firm_id, &row).await?;
    let title = format!("Vencimento: {}", kind_label(&row.kind));
    let body = alert_body(days_until, due_on);
    let link = format!("/erp/juridico/vencimentos?obligation={id}");
    let mut notified = insert_notifications(firm_id, &recipients.users, &title, &body, &link).await?;
    query!(
        "UPDATE document_obligation_alerts SET recipient_count = {notified}
            WHERE firm_id = {firm_id} AND obligation_id = {id} AND due_on = {due_on} AND slot = {slot}"
    )
    .update()
    .await?;
    if !recipients.admins.is_empty() {
        // The responsible member is gone, so the admins who may see the item are told to reassign it.
        let title = format!("Vencimento sem responsável ativo: {}", kind_label(&row.kind));
        notified += insert_notifications(firm_id, &recipients.admins, &title, &body, &link).await?;
    }
    Ok(Some((true, notified)))
}

/// Locks the obligation when it is open and not snoozed past `today`.
async fn load_due_row(firm_id: i64, id: i64, today: Date) -> laravel::Result<Option<DueRow>> {
    let rows = query!(
        "SELECT id, kind, due_on, lead_days, responsible_user_id, legal_case_id, vault_document_id
            FROM document_obligations
            WHERE firm_id = {firm_id} AND id = {id} AND status = 'aberta'
                AND (snoozed_until IS NULL OR snoozed_until <= {today})
            FOR UPDATE"
    )
    .select_as::<DueRow>()
    .await?;
    Ok(rows.into_iter().next())
}

/// Returns `false` when another worker already claimed this (obligation, due date, slot).
async fn claim_alert_slot(firm_id: i64, id: i64, due_on: Date, slot: i64) -> laravel::Result<bool> {
    let claimed = query!(
        "INSERT INTO document_obligation_alerts (firm_id, obligation_id, due_on, slot)
            VALUES ({firm_id}, {id}, {due_on}, {slot})
            ON CONFLICT (firm_id, obligation_id, due_on, slot) DO NOTHING
            RETURNING id"
    )
    .scalar::<i64>()
    .await?;
    Ok(claimed.is_some())
}

/// Inserts one in-app notification per user and returns how many were written.
async fn insert_notifications(
    firm_id: i64,
    user_ids: &[i64],
    title: &str,
    body: &str,
    link: &str,
) -> laravel::Result<u32> {
    let mut notified = 0_u32;
    for user_id in user_ids {
        query!(
            "INSERT INTO in_app_notifications (firm_id, user_id, kind, title, body, link_url)
                VALUES ({firm_id}, {user_id}, {NOTIFICATION_KIND}, {title}, {body}, {link})"
        )
        .statement()
        .await?;
        notified += 1;
    }
    Ok(notified)
}

struct Recipients {
    /// Active responsible member and case team, each of whom may see the item.
    users: Vec<i64>,
    /// Admins who may see the item, notified only when the responsible member is gone.
    admins: Vec<i64>,
}

/// Recipients of one obligation. The responsible member (when active) and the case team (the case's responsible lawyer
/// and `case_members`) get the alert. A member who is not active, or who cannot see the case or the document, is never
/// notified. When the responsible member is missing, suspended or removed, the active admins who may see the item get a
/// reassignment notice instead.
async fn recipients_for(firm_id: i64, row: &DueRow) -> laravel::Result<Recipients> {
    let (candidates, responsible_gone) = candidate_members(firm_id, row).await?;
    let mut users = Vec::new();
    for user_id in candidates {
        if is_active_member(firm_id, user_id).await? && can_see_row(firm_id, user_id, row).await? {
            users.push(user_id);
        }
    }
    let admins = if responsible_gone {
        admins_to_notify(firm_id, row, &users).await?
    } else {
        Vec::new()
    };
    Ok(Recipients { users, admins })
}

/// The responsible member and the case team, sorted and deduplicated; the flag is set when the responsible member is
/// missing or not active.
async fn candidate_members(firm_id: i64, row: &DueRow) -> laravel::Result<(Vec<i64>, bool)> {
    let mut candidates: Vec<i64> = Vec::new();
    let mut responsible_gone = true;
    if let Some(responsible) = row.responsible_user_id
        && is_active_member(firm_id, responsible).await?
    {
        candidates.push(responsible);
        responsible_gone = false;
    }
    if let Some(case_id) = row.legal_case_id {
        let team = query!(
            "SELECT user_id FROM case_members WHERE firm_id = {firm_id} AND legal_case_id = {case_id}
             UNION
             SELECT responsible_user_id FROM legal_cases
                WHERE firm_id = {firm_id} AND id = {case_id} AND responsible_user_id IS NOT NULL"
        )
        .select_as::<(i64,)>()
        .await?;
        candidates.extend(team.into_iter().map(|(user_id,)| user_id));
    }
    candidates.sort_unstable();
    candidates.dedup();
    Ok((candidates, responsible_gone))
}

/// Active admins who may see the item and are not already notified as regular recipients.
async fn admins_to_notify(firm_id: i64, row: &DueRow, users: &[i64]) -> laravel::Result<Vec<i64>> {
    let admin_ids = query!(
        "SELECT member.user_id FROM firm_user AS member
            JOIN profiles ON profiles.id = member.profile_id
            WHERE member.firm_id = {firm_id} AND member.active AND member.status = 'ativo'
                AND member.removed_at IS NULL AND profiles.name = 'Administrator'
            ORDER BY member.user_id"
    )
    .select_as::<(i64,)>()
    .await?;
    let mut admins = Vec::new();
    for (user_id,) in admin_ids {
        if !users.contains(&user_id) && can_see_row(firm_id, user_id, row).await? {
            admins.push(user_id);
        }
    }
    Ok(admins)
}

/// The visibility rule of [`visible_to`], evaluated for one user during a sweep (there is no request user).
async fn can_see_row(firm_id: i64, user_id: i64, row: &DueRow) -> laravel::Result<bool> {
    if let Some(case_id) = row.legal_case_id {
        let visible = LegalCase::query()
            .filter(LegalCase::id.eq(case_id) & LegalCase::disclosure_visibility(user_id, firm_id))
            .exists()
            .await?;
        if !visible {
            return Ok(false);
        }
    }
    if let Some(document_id) = row.vault_document_id {
        let Some(user) = User::query().filter(User::id.eq(user_id)).first().await? else {
            return Ok(false);
        };
        return document_visible_to(&user, firm_id, document_id).await;
    }
    Ok(true)
}
