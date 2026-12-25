//! In-app and e-mail notification service (#101).
//!
//! Enforces active firm membership, `LegalCase::can_view_id` visibility, sealed-case redaction,
//! per-user preferences, idempotent deduplication, and encrypted `mail_outbox` enqueueing.

pub mod client_activity;
pub mod digest;
pub mod events;
pub mod sweeps;

use std::collections::HashSet;

use laravel::db;
use laravel::time::{Timestamp, ToSpan};
use serde::Serialize;

use crate::models::notification::{
    DEFAULT_FATAL_LEAD_DAYS, DEFAULT_HEARING_LEAD_HOURS, DEFAULT_SOFT_LEAD_DAYS, DELIVERY_EMAIL, DELIVERY_IN_APP_ONLY,
};
use crate::models::{LegalCase, NotificationPreference};
use crate::services::mail_outbox::{self, CATEGORY_NOTIFICATION, NewOutboxMail};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotificationCategory {
    PublicationReview,
    StagnationAlert,
    DeadlineWorkflow,
    DeadlineReminder,
    CalendarProposal,
    Hearing,
    ClientActivity,
    /// Someone outside the firm waits for an answer. It has no preference switch: nobody else would see it.
    InboxMessage,
}

#[derive(Clone, Debug, Serialize)]
pub struct EffectivePreferences {
    pub delivery_mode: String,
    pub deadline_soft_lead_days: i32,
    pub deadline_fatal_lead_days: i32,
    pub hearing_lead_hours: i32,
    pub notify_publication_reviews: bool,
    pub notify_stagnation_alerts: bool,
    pub notify_deadline_workflow: bool,
    pub notify_deadline_reminders: bool,
    pub notify_calendar_proposals: bool,
    pub notify_hearings: bool,
    pub notify_client_activity: bool,
}

impl Default for EffectivePreferences {
    fn default() -> Self {
        Self {
            delivery_mode: DELIVERY_IN_APP_ONLY.to_string(),
            deadline_soft_lead_days: DEFAULT_SOFT_LEAD_DAYS,
            deadline_fatal_lead_days: DEFAULT_FATAL_LEAD_DAYS,
            hearing_lead_hours: DEFAULT_HEARING_LEAD_HOURS,
            notify_publication_reviews: true,
            notify_stagnation_alerts: true,
            notify_deadline_workflow: true,
            notify_deadline_reminders: true,
            notify_calendar_proposals: true,
            notify_hearings: true,
            notify_client_activity: true,
        }
    }
}

impl EffectivePreferences {
    pub fn from_model(pref: NotificationPreference) -> Self {
        Self {
            delivery_mode: pref.delivery_mode,
            deadline_soft_lead_days: pref.deadline_soft_lead_days,
            deadline_fatal_lead_days: pref.deadline_fatal_lead_days,
            hearing_lead_hours: pref.hearing_lead_hours,
            notify_publication_reviews: pref.notify_publication_reviews,
            notify_stagnation_alerts: pref.notify_stagnation_alerts,
            notify_deadline_workflow: pref.notify_deadline_workflow,
            notify_deadline_reminders: pref.notify_deadline_reminders,
            notify_calendar_proposals: pref.notify_calendar_proposals,
            notify_hearings: pref.notify_hearings,
            notify_client_activity: pref.notify_client_activity,
        }
    }

    pub fn is_enabled(&self, category: NotificationCategory) -> bool {
        match category {
            NotificationCategory::PublicationReview => self.notify_publication_reviews,
            NotificationCategory::StagnationAlert => self.notify_stagnation_alerts,
            NotificationCategory::DeadlineWorkflow => self.notify_deadline_workflow,
            NotificationCategory::DeadlineReminder => self.notify_deadline_reminders,
            NotificationCategory::CalendarProposal => self.notify_calendar_proposals,
            NotificationCategory::Hearing => self.notify_hearings,
            NotificationCategory::ClientActivity => self.notify_client_activity,
            NotificationCategory::InboxMessage => true,
        }
    }
}

pub struct NotifyPayload {
    pub firm_id: i64,
    pub legal_case_id: Option<i64>,
    pub category: NotificationCategory,
    pub kind: String,
    pub title: String,
    pub body: String,
    pub link_url: Option<String>,
    pub dedupe_key: Option<String>,
}

pub async fn preferences_for_user(firm_id: i64, user_id: i64) -> laravel::Result<EffectivePreferences> {
    let pref = NotificationPreference::query()
        .filter(NotificationPreference::firm_id.eq(firm_id) & NotificationPreference::user_id.eq(user_id))
        .first()
        .await?;
    Ok(pref.map(EffectivePreferences::from_model).unwrap_or_default())
}

pub async fn upsert_preferences(
    firm_id: i64,
    user_id: i64,
    prefs: &EffectivePreferences,
) -> laravel::Result<EffectivePreferences> {
    let now = laravel::now().timestamp();
    db::query!(
        "INSERT INTO notification_preferences (
            firm_id, user_id, delivery_mode, deadline_soft_lead_days, deadline_fatal_lead_days,
            hearing_lead_hours, notify_publication_reviews, notify_stagnation_alerts,
            notify_deadline_workflow, notify_deadline_reminders, notify_calendar_proposals,
            notify_hearings, notify_client_activity, updated_at
        )
        VALUES (
            {firm_id}, {user_id}, {prefs.delivery_mode}, {prefs.deadline_soft_lead_days},
            {prefs.deadline_fatal_lead_days}, {prefs.hearing_lead_hours},
            {prefs.notify_publication_reviews}, {prefs.notify_stagnation_alerts},
            {prefs.notify_deadline_workflow}, {prefs.notify_deadline_reminders},
            {prefs.notify_calendar_proposals}, {prefs.notify_hearings}, {prefs.notify_client_activity}, {now}
        )
        ON CONFLICT (firm_id, user_id) DO UPDATE SET
            delivery_mode = EXCLUDED.delivery_mode,
            deadline_soft_lead_days = EXCLUDED.deadline_soft_lead_days,
            deadline_fatal_lead_days = EXCLUDED.deadline_fatal_lead_days,
            hearing_lead_hours = EXCLUDED.hearing_lead_hours,
            notify_publication_reviews = EXCLUDED.notify_publication_reviews,
            notify_stagnation_alerts = EXCLUDED.notify_stagnation_alerts,
            notify_deadline_workflow = EXCLUDED.notify_deadline_workflow,
            notify_deadline_reminders = EXCLUDED.notify_deadline_reminders,
            notify_calendar_proposals = EXCLUDED.notify_calendar_proposals,
            notify_hearings = EXCLUDED.notify_hearings,
            notify_client_activity = EXCLUDED.notify_client_activity,
            updated_at = EXCLUDED.updated_at"
    )
    .statement()
    .await?;

    preferences_for_user(firm_id, user_id).await
}

/// Sends an in-app notification (and optional outbox e-mail per preferences) to each eligible recipient.
/// Returns the number of new in-app notifications inserted.
pub async fn notify_users(recipient_ids: &[i64], payload: &NotifyPayload) -> laravel::Result<u64> {
    let mut seen = HashSet::new();
    let mut sent = 0_u64;
    for &user_id in recipient_ids {
        if !seen.insert(user_id) {
            continue;
        }
        if notify_one_user(user_id, payload).await? {
            sent += 1;
        }
    }
    Ok(sent)
}

async fn notify_one_user(user_id: i64, payload: &NotifyPayload) -> laravel::Result<bool> {
    if !is_active_member(user_id, payload.firm_id).await? {
        return Ok(false);
    }
    if !LegalCase::can_view_id(user_id, payload.firm_id, payload.legal_case_id).await? {
        return Ok(false);
    }
    let prefs = preferences_for_user(payload.firm_id, user_id).await?;
    if !prefs.is_enabled(payload.category) {
        return Ok(false);
    }

    let now = laravel::now().timestamp();
    let immediate_email = prefs.delivery_mode == DELIVERY_EMAIL;
    persist_notification(user_id, payload, now, immediate_email).await
}

async fn persist_notification(
    user_id: i64,
    payload: &NotifyPayload,
    now: Timestamp,
    immediate_email: bool,
) -> laravel::Result<bool> {
    db::transaction(async |tx| {
        let recipient_email = if immediate_email && !emailed_recently(user_id, payload, now).await? {
            active_user_email_tx(tx, user_id).await?
        } else {
            None
        };
        let digest_sent_at = recipient_email.is_some().then_some(now);
        let Some(notif_id) = insert_notification_tx(tx, user_id, payload, now, digest_sent_at).await? else {
            return Ok(false);
        };
        if let Some(email) = recipient_email {
            enqueue_immediate_email_tx(tx, user_id, notif_id, payload, email).await?;
        }
        Ok(true)
    })
    .await
}

const WEBSITE_CONTACT_EMAIL_INTERVAL_MINUTES: i64 = 10;

/// Whether this member got an e-mail about a website contact minutes ago. The notice in the app is stored all the same.
/// Holds the membership until the transaction ends, so that two contacts at once cause one e-mail.
async fn emailed_recently(user_id: i64, payload: &NotifyPayload, now: Timestamp) -> laravel::Result<bool> {
    if payload.kind != client_activity::KIND_WEBSITE_CONTACT {
        return Ok(false);
    }
    let firm_id = payload.firm_id;
    db::query!("SELECT id FROM firm_user WHERE firm_id = {firm_id} AND user_id = {user_id} FOR NO KEY UPDATE")
        .select_as::<(i64,)>()
        .await?;
    let since = now - WEBSITE_CONTACT_EMAIL_INTERVAL_MINUTES.minutes();
    let emailed = db::query!(
        "SELECT EXISTS(
            SELECT 1 FROM in_app_notifications
            WHERE firm_id = {firm_id} AND user_id = {user_id} AND kind = {payload.kind} AND digest_sent_at > {since}
        )"
    )
    .scalar::<bool>()
    .await?;
    Ok(emailed.unwrap_or(false))
}

async fn is_active_member(user_id: i64, firm_id: i64) -> laravel::Result<bool> {
    let active = db::query!(
        "SELECT 1 FROM firm_user
         WHERE firm_id = {firm_id} AND user_id = {user_id}
           AND active = true AND status = 'ativo' AND removed_at IS NULL
         LIMIT 1"
    )
    .scalar::<i32>()
    .await?
    .is_some();
    Ok(active)
}

async fn active_user_email_tx(tx: &mut db::Transaction<'_>, user_id: i64) -> laravel::Result<Option<String>> {
    tx.query("SELECT email FROM users WHERE id = $1 AND deleted_at IS NULL")
        .bind(user_id)
        .scalar::<String>()
        .await
}

async fn insert_notification_tx(
    tx: &mut db::Transaction<'_>,
    user_id: i64,
    payload: &NotifyPayload,
    now: Timestamp,
    digest_sent_at: Option<Timestamp>,
) -> laravel::Result<Option<i64>> {
    tx.query(
        "INSERT INTO in_app_notifications (
            firm_id, user_id, legal_case_id, kind, title, body, link_url, dedupe_key, digest_sent_at, created_at
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
        ON CONFLICT (firm_id, user_id, dedupe_key) WHERE dedupe_key IS NOT NULL DO NOTHING
        RETURNING id",
    )
    .bind(payload.firm_id)
    .bind(user_id)
    .bind(payload.legal_case_id)
    .bind(&payload.kind)
    .bind(&payload.title)
    .bind(&payload.body)
    .bind(&payload.link_url)
    .bind(&payload.dedupe_key)
    .bind(digest_sent_at)
    .bind(now)
    .scalar::<i64>()
    .await
}

async fn enqueue_immediate_email_tx(
    tx: &mut db::Transaction<'_>,
    user_id: i64,
    notif_id: i64,
    payload: &NotifyPayload,
    recipient_email: String,
) -> laravel::Result<()> {
    let text_body = match &payload.link_url {
        Some(link) => format!("{}\n\nAcesse no ActaZ: {link}", payload.body),
        None => payload.body.clone(),
    };
    mail_outbox::enqueue_in_tx(
        tx,
        NewOutboxMail {
            firm_id: payload.firm_id,
            recipient_user_id: Some(user_id),
            recipient_email,
            subject: format!("[ActaZ] {}", payload.title),
            text_body,
            category: CATEGORY_NOTIFICATION.to_string(),
            dedupe_key: Some(format!("notif:{notif_id}")),
        },
    )
    .await?;
    Ok(())
}
