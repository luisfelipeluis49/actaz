use laravel::db::{self, Transaction, query};
use laravel::time::Timestamp;
use serde::Serialize;
use serde_json::{Value, json};

use crate::models::{ChannelCaptureEntry, record_activity};

#[derive(Clone, Debug, Default)]
pub struct InboxFilters {
    pub channel: Option<String>,
    pub status: Option<String>,
    pub assigned: Option<String>,
    pub potential_duplicate_only: bool,
    pub needs_human_reply_only: bool,
}

#[derive(Debug, db::FromRow)]
struct InboxJoinRow {
    id: i64,
    contact_id: i64,
    contact_name: String,
    contact_type: String,
    interaction_id: Option<i64>,
    channel: String,
    entry_point: Option<String>,
    whatsapp_thread_id: Option<i64>,
    portal_requirement_id: Option<i64>,
    portal_case_id: Option<i64>,
    status: String,
    assigned_user_id: Option<i64>,
    assigned_user_name: Option<String>,
    assigned_at: Option<Timestamp>,
    handled_by_user_id: Option<i64>,
    handled_by_user_name: Option<String>,
    handled_at: Option<Timestamp>,
    potential_duplicate: bool,
    duplicate_candidate_ids: Value,
    needs_human_reply: bool,
    matched_by: Option<String>,
    revision: i64,
    captured_at: Timestamp,
}

#[derive(Debug, Serialize)]
pub struct InboxItem {
    pub id: i64,
    pub contact_id: i64,
    pub contact_name: String,
    pub contact_type: String,
    pub interaction_id: Option<i64>,
    pub channel: String,
    pub entry_point: Option<String>,
    pub whatsapp_thread_id: Option<i64>,
    pub portal_requirement_id: Option<i64>,
    pub portal_case_id: Option<i64>,
    pub status: String,
    pub assigned_user_id: Option<i64>,
    pub assigned_user_name: Option<String>,
    pub assigned_at: Option<i64>,
    pub handled_by_user_id: Option<i64>,
    pub handled_by_user_name: Option<String>,
    pub handled_at: Option<i64>,
    pub potential_duplicate: bool,
    pub duplicate_candidate_ids: Vec<i64>,
    pub needs_human_reply: bool,
    pub matched_by: Option<String>,
    pub revision: i64,
    pub captured_at: i64,
}

impl From<InboxJoinRow> for InboxItem {
    fn from(row: InboxJoinRow) -> Self {
        let duplicate_candidate_ids = row
            .duplicate_candidate_ids
            .as_array()
            .map(|arr| arr.iter().filter_map(Value::as_i64).collect())
            .unwrap_or_default();
        Self {
            id: row.id,
            contact_id: row.contact_id,
            contact_name: row.contact_name,
            contact_type: row.contact_type,
            interaction_id: row.interaction_id,
            channel: row.channel,
            entry_point: row.entry_point,
            whatsapp_thread_id: row.whatsapp_thread_id,
            portal_requirement_id: row.portal_requirement_id,
            portal_case_id: row.portal_case_id,
            status: row.status,
            assigned_user_id: row.assigned_user_id,
            assigned_user_name: row.assigned_user_name,
            assigned_at: row.assigned_at.map(|ts| ts.as_second()),
            handled_by_user_id: row.handled_by_user_id,
            handled_by_user_name: row.handled_by_user_name,
            handled_at: row.handled_at.map(|ts| ts.as_second()),
            potential_duplicate: row.potential_duplicate,
            duplicate_candidate_ids,
            needs_human_reply: row.needs_human_reply,
            matched_by: row.matched_by,
            revision: row.revision,
            captured_at: row.captured_at.as_second(),
        }
    }
}

/// Splits the `assigned` filter into (specific assignee, unassigned-only).
fn assigned_filter(mode: Option<&str>, current_user_id: i64) -> (Option<i64>, bool) {
    let user = match mode {
        Some("me") => Some(current_user_id),
        Some(other) if other != "unassigned" => other.parse::<i64>().ok(),
        _ => None,
    };
    (user, mode == Some("unassigned"))
}

pub async fn list_entries(
    firm_id: i64,
    filters: &InboxFilters,
    current_user_id: i64,
) -> laravel::Result<Vec<InboxItem>> {
    let channel = filters.channel.as_deref();
    let status = filters.status.as_deref();
    let (assigned_user_filter, unassigned_only) = assigned_filter(filters.assigned.as_deref(), current_user_id);
    let dup_only = filters.potential_duplicate_only;
    let reply_only = filters.needs_human_reply_only;

    let rows = query!(
        "SELECT e.id, e.contact_id, c.name AS contact_name, c.contact_type,
                e.interaction_id, e.channel, e.entry_point, e.whatsapp_thread_id,
                e.portal_requirement_id, dr.legal_case_id AS portal_case_id,
                e.status, e.assigned_user_id, au.name AS assigned_user_name, e.assigned_at,
                e.handled_by_user_id, hu.name AS handled_by_user_name, e.handled_at,
                e.potential_duplicate, e.duplicate_candidate_ids, e.needs_human_reply,
                e.matched_by, e.revision, e.captured_at
         FROM channel_capture_entries e
         JOIN contacts c ON c.firm_id = e.firm_id AND c.id = e.contact_id
         LEFT JOIN document_requirements dr ON dr.firm_id = e.firm_id AND dr.id = e.portal_requirement_id
         LEFT JOIN users au ON au.id = e.assigned_user_id
         LEFT JOIN users hu ON hu.id = e.handled_by_user_id
         WHERE e.firm_id = {firm_id}
           AND c.anonymized_at IS NULL
           AND ({channel}::text IS NULL OR e.channel = {channel})
           AND ({status}::text IS NULL OR e.status = {status})
           AND (NOT {unassigned_only} OR e.assigned_user_id IS NULL)
           AND ({assigned_user_filter}::bigint IS NULL OR e.assigned_user_id = {assigned_user_filter})
           AND (NOT {dup_only} OR e.potential_duplicate = TRUE)
           AND (NOT {reply_only} OR e.needs_human_reply = TRUE)
         ORDER BY e.captured_at DESC, e.id DESC
         LIMIT 100"
    )
    .select_as::<InboxJoinRow>()
    .await?;

    Ok(rows.into_iter().map(InboxItem::from).collect())
}

async fn find_entry(firm_id: i64, entry_id: i64) -> laravel::Result<ChannelCaptureEntry> {
    ChannelCaptureEntry::query()
        .filter(ChannelCaptureEntry::firm_id.eq(firm_id) & ChannelCaptureEntry::id.eq(entry_id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

/// Maps a missed optimistic-lock update (`revision` mismatch) to a 409.
fn require_updated(updated: Option<ChannelCaptureEntry>) -> laravel::Result<ChannelCaptureEntry> {
    updated.ok_or_else(|| {
        laravel::abort_with(
            409,
            "Esta entrada foi atualizada por outro usuário. Recarregue a página.",
        )
    })
}

async fn ensure_active_member(tx: &mut Transaction<'_>, firm_id: i64, user_id: i64) -> laravel::Result<()> {
    let active = tx
        .query("SELECT id FROM firm_user WHERE firm_id = $1 AND user_id = $2 AND active")
        .bind(firm_id)
        .bind(user_id)
        .scalar::<i64>()
        .await?;
    if active.is_none() {
        return Err(laravel::abort_with(422, "Selecione um membro ativo do escritório."));
    }
    Ok(())
}

/// Optimistic-lock update of the assignee; `None` unassigns.
async fn apply_assignment(
    tx: &mut Transaction<'_>,
    firm_id: i64,
    entry_id: i64,
    expected_revision: i64,
    assignee: Option<i64>,
    actor_user_id: i64,
) -> laravel::Result<ChannelCaptureEntry> {
    let now = laravel::now();
    let assigned_by = assignee.map(|_| actor_user_id);
    let assigned_at = assignee.map(|_| now.clone());
    let updated = tx
        .query(
            "UPDATE channel_capture_entries
             SET assigned_user_id = $1, assigned_by_user_id = $2, assigned_at = $3,
                 revision = revision + 1, updated_at = $4
             WHERE firm_id = $5 AND id = $6 AND revision = $7
             RETURNING *",
        )
        .bind(assignee)
        .bind(assigned_by)
        .bind(assigned_at)
        .bind(now)
        .bind(firm_id)
        .bind(entry_id)
        .bind(expected_revision)
        .select_one_as::<ChannelCaptureEntry>()
        .await?;
    require_updated(updated)
}

pub async fn assign_entry(
    firm_id: i64,
    entry_id: i64,
    actor_user_id: i64,
    assignee_user_id: Option<i64>,
    expected_revision: i64,
) -> laravel::Result<ChannelCaptureEntry> {
    db::transaction(async |tx| {
        find_entry(firm_id, entry_id).await?;
        if let Some(uid) = assignee_user_id {
            ensure_active_member(tx, firm_id, uid).await?;
        }
        let entry = apply_assignment(
            tx,
            firm_id,
            entry_id,
            expected_revision,
            assignee_user_id,
            actor_user_id,
        )
        .await?;
        let details = json!({
            "entry_id": entry.id,
            "assigned_user_id": assignee_user_id,
            "revision": entry.revision,
        });
        record_entry_activity(firm_id, actor_user_id, "channel_capture.assigned", entry.id, details).await?;
        Ok(entry)
    })
    .await
}

/// Optimistic-lock status change; handling stamps the actor, reopening clears it.
async fn apply_status(
    tx: &mut Transaction<'_>,
    existing: &ChannelCaptureEntry,
    status: &str,
    actor_user_id: i64,
    expected_revision: i64,
) -> laravel::Result<ChannelCaptureEntry> {
    let now = laravel::now();
    let (handled_by, handled_at, needs_reply) = if status == "handled" {
        (Some(actor_user_id), Some(now.clone()), false)
    } else {
        (None, None, existing.needs_human_reply)
    };
    let updated = tx
        .query(
            "UPDATE channel_capture_entries
             SET status = $1, handled_by_user_id = $2, handled_at = $3, needs_human_reply = $4,
                 revision = revision + 1, updated_at = $5
             WHERE firm_id = $6 AND id = $7 AND revision = $8
             RETURNING *",
        )
        .bind(status)
        .bind(handled_by)
        .bind(handled_at)
        .bind(needs_reply)
        .bind(now)
        .bind(existing.firm_id)
        .bind(existing.id)
        .bind(expected_revision)
        .select_one_as::<ChannelCaptureEntry>()
        .await?;
    require_updated(updated)
}

pub async fn update_status(
    firm_id: i64,
    entry_id: i64,
    actor_user_id: i64,
    status: &str,
    expected_revision: i64,
) -> laravel::Result<ChannelCaptureEntry> {
    if !matches!(status, "pending" | "handled") {
        return Err(laravel::abort_with(422, "Status inválido."));
    }
    db::transaction(async |tx| {
        let existing = find_entry(firm_id, entry_id).await?;
        let entry = apply_status(tx, &existing, status, actor_user_id, expected_revision).await?;
        let details = json!({ "entry_id": entry.id, "status": entry.status, "revision": entry.revision });
        record_entry_activity(
            firm_id,
            actor_user_id,
            "channel_capture.status_updated",
            entry.id,
            details,
        )
        .await?;
        Ok(entry)
    })
    .await
}

async fn record_entry_activity(
    firm_id: i64,
    actor_user_id: i64,
    action: &str,
    entry_id: i64,
    details: Value,
) -> laravel::Result<()> {
    let subject = Some("channel_capture_entry");
    record_activity(
        Some(firm_id),
        Some(actor_user_id),
        action,
        subject,
        Some(entry_id),
        details,
    )
    .await?;
    Ok(())
}
