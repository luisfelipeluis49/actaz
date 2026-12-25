use laravel::auth::Authenticated;
use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::InvalidInput;
use serde::Serialize;

use crate::http::middleware::resolve_firm::FirmContext;
use crate::models::notification::{DELIVERY_MODES, MailOutboxPolicy, NotificationPreferencePolicy};
use crate::models::{FirmUser, InAppNotification, InAppNotificationPolicy, Profile, User};
use crate::services::mail_outbox;
use crate::services::notifications::{self, EffectivePreferences};

const PER_PAGE: i64 = 25;

#[laravel::query]
pub struct NotificationFilters {
    pub filter: Option<String>,
    pub page: Option<u64>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdatePreferencesInput {
    #[validate(required.message("Selecione o modo de entrega."))]
    pub delivery_mode: String,
    #[validate(
        required.message("Informe a antecedência do prazo interno."),
        min_value(1).message("Use entre 1 e 30 dias."),
        max_value(30).message("Use entre 1 e 30 dias.")
    )]
    pub deadline_soft_lead_days: i32,
    #[validate(
        required.message("Informe a antecedência do prazo fatal."),
        min_value(1).message("Use entre 1 e 30 dias."),
        max_value(30).message("Use entre 1 e 30 dias.")
    )]
    pub deadline_fatal_lead_days: i32,
    #[validate(
        required.message("Informe a antecedência para audiências e perícias."),
        min_value(1).message("Use entre 1 e 168 horas."),
        max_value(168).message("Use entre 1 e 168 horas.")
    )]
    pub hearing_lead_hours: i32,
    pub notify_publication_reviews: bool,
    pub notify_stagnation_alerts: bool,
    pub notify_deadline_workflow: bool,
    pub notify_deadline_reminders: bool,
    pub notify_calendar_proposals: bool,
    pub notify_hearings: bool,
    pub notify_client_activity: bool,
}

#[derive(Serialize)]
struct PaginatedNotifications {
    items: Vec<InAppNotification>,
    page: u64,
    per_page: i64,
    total: i64,
    has_more: bool,
}

pub async fn index(
    Authenticated(user): Authenticated<User>,
    Query(query): Query<NotificationFilters>,
) -> laravel::Result<Page> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(InAppNotificationPolicy::view_any, ctx.firm.id).await?;

    let filter = match query.filter.as_deref() {
        Some("unread") => "unread",
        _ => "all",
    };
    let page = query.page.unwrap_or(1).clamp(1, 10_000);
    let notifications = load_page(ctx.firm.id, user.id, filter, page).await?;
    let unread_count = count_unread(ctx.firm.id, user.id).await?;
    let preferences = notifications::preferences_for_user(ctx.firm.id, user.id).await?;
    let is_admin = is_firm_admin(&ctx.membership).await?;
    user.authorize(MailOutboxPolicy::view_failures, ctx.firm.id).await?;
    let outbox_recent_failures = mail_outbox::recent_failures(ctx.firm.id, user.id, is_admin).await?;

    Ok(inertia::render(
        "Erp/Notifications/Index",
        props! {
            notifications => notifications,
            unread_count => unread_count,
            filter => filter,
            preferences => preferences,
            outbox_recent_failures => outbox_recent_failures,
        },
    )
    .without_ssr())
}

pub async fn mark_read(Authenticated(user): Authenticated<User>, Params(id): Params<i64>) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    let notification = InAppNotification::query()
        .filter(InAppNotification::id.eq(id) & InAppNotification::visible_to(user.id, ctx.firm.id))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    user.authorize(InAppNotificationPolicy::mark_read, &notification)
        .await?;

    let now = laravel::now().timestamp();
    db::query!(
        "UPDATE in_app_notifications SET read_at = {now}
         WHERE firm_id = {ctx.firm.id} AND user_id = {user.id} AND id = {id} AND read_at IS NULL"
    )
    .update()
    .await?;

    Ok(Redirect::back())
}

pub async fn mark_all_read(Authenticated(user): Authenticated<User>) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(InAppNotificationPolicy::view_any, ctx.firm.id).await?;

    let now = laravel::now().timestamp();
    let visible_ids: Vec<i64> = InAppNotification::query()
        .filter(InAppNotification::visible_to(user.id, ctx.firm.id) & InAppNotification::read_at.is_null())
        .get()
        .await?
        .into_iter()
        .map(|n| n.id)
        .collect();
    mark_ids_read(ctx.firm.id, user.id, &visible_ids, now).await?;

    Ok(Redirect::back().with("status", "Todas as notificações foram marcadas como lidas."))
}

pub async fn update_preferences(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<UpdatePreferencesInput>,
) -> laravel::Result<Redirect> {
    let ctx = FirmContext::resolve_for_user(&user).await?;
    user.authorize(NotificationPreferencePolicy::manage, ctx.firm.id)
        .await?;

    if !DELIVERY_MODES.contains(&input.delivery_mode.as_str()) {
        let mut errors = InvalidInput::new();
        errors.add("delivery_mode", "Modo de entrega inválido.");
        return Err(errors.into());
    }

    let prefs = EffectivePreferences {
        delivery_mode: input.delivery_mode,
        deadline_soft_lead_days: input.deadline_soft_lead_days,
        deadline_fatal_lead_days: input.deadline_fatal_lead_days,
        hearing_lead_hours: input.hearing_lead_hours,
        notify_publication_reviews: input.notify_publication_reviews,
        notify_stagnation_alerts: input.notify_stagnation_alerts,
        notify_deadline_workflow: input.notify_deadline_workflow,
        notify_deadline_reminders: input.notify_deadline_reminders,
        notify_calendar_proposals: input.notify_calendar_proposals,
        notify_hearings: input.notify_hearings,
        notify_client_activity: input.notify_client_activity,
    };
    notifications::upsert_preferences(ctx.firm.id, user.id, &prefs).await?;

    Ok(Redirect::to("/erp/notificacoes").with("status", "Preferências de notificação atualizadas."))
}

async fn load_page(firm_id: i64, user_id: i64, filter: &str, page: u64) -> laravel::Result<PaginatedNotifications> {
    let offset = (page.saturating_sub(1) as i64).saturating_mul(PER_PAGE);
    let only_unread = filter == "unread";
    let mut q = InAppNotification::query().filter(InAppNotification::visible_to(user_id, firm_id));
    if only_unread {
        q = q.filter(InAppNotification::read_at.is_null());
    }
    let total = q.clone().count().await? as i64;
    let items = q
        .order_by(InAppNotification::created_at.desc())
        .order_by(InAppNotification::id.desc())
        .limit(PER_PAGE as u64)
        .offset(offset as u64)
        .get()
        .await?;

    Ok(PaginatedNotifications {
        has_more: offset + (items.len() as i64) < total,
        items,
        page,
        per_page: PER_PAGE,
        total,
    })
}

async fn count_unread(firm_id: i64, user_id: i64) -> laravel::Result<i64> {
    let count = InAppNotification::query()
        .filter(InAppNotification::visible_to(user_id, firm_id) & InAppNotification::read_at.is_null())
        .count()
        .await?;
    Ok(count as i64)
}

async fn mark_ids_read(firm_id: i64, user_id: i64, ids: &[i64], now: laravel::time::Timestamp) -> laravel::Result<()> {
    if ids.is_empty() {
        return Ok(());
    }
    db::transaction(async |tx| {
        for &id in ids {
            tx.query(
                "UPDATE in_app_notifications SET read_at = $1
                 WHERE firm_id = $2 AND user_id = $3 AND id = $4 AND read_at IS NULL",
            )
            .bind(now)
            .bind(firm_id)
            .bind(user_id)
            .bind(id)
            .update()
            .await?;
        }
        Ok(())
    })
    .await
}

async fn is_firm_admin(membership: &FirmUser) -> laravel::Result<bool> {
    let profile = Profile::find_or_fail(membership.profile_id).await?;
    Ok(profile.name == "Administrator")
}
