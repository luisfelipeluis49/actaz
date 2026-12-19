use app::models::{Firm, InAppNotification, User};
use laravel::testing::prelude::*;
use serde_json::json;

use crate::common::members::{ADMIN_EMAIL, LAWYER_EMAIL, add_member, seeded_firm, seeded_profile, seeded_user};

#[laravel::test(app = app::testing::create)]
async fn inbox_renders_inertia_props_and_shared_unread_count(app: Application) -> laravel::Result<()> {
    let firm = seeded_firm().await?;
    let lawyer = seeded_user(LAWYER_EMAIL).await?;
    for i in 1..=12 {
        InAppNotification::notify(
            firm.id,
            lawyer.id,
            "deadline_assigned",
            &format!("Notificação {i}"),
            &format!("Corpo da notificação {i}"),
            Some("/erp/juridico/prazos"),
        )
        .await?;
    }

    let response = app
        .get("/erp/notificacoes")
        .acting_as(&lawyer)
        .header("x-inertia", "true")
        .await;
    response.assert_ok();
    let page: serde_json::Value = response.json();
    assert_eq!(page["component"], "Erp/Notifications/Index");
    assert_eq!(page["props"]["unread_count"], 12);
    assert_eq!(page["props"]["unread_notifications_count"], 12);
    assert_eq!(page["props"]["filter"], "all");
    assert_eq!(page["props"]["notifications"]["total"], 12);
    assert!(page["props"]["outbox_recent_failures"].is_array());
    assert!(page["props"]["preferences"].is_object());
    Ok(())
}

#[laravel::test(app = app::testing::create)]
async fn cross_user_and_cross_firm_mark_read_returns_uniform_404(app: Application) -> laravel::Result<()> {
    let firm_a = seeded_firm().await?;
    let admin_a = seeded_user(ADMIN_EMAIL).await?;
    let lawyer_a = seeded_user(LAWYER_EMAIL).await?;
    let notif = InAppNotification::notify(firm_a.id, admin_a.id, "deadline_assigned", "T", "B", None).await?;
    let path = format!("/erp/notificacoes/{}/ler", notif.id);

    app.post(&path).acting_as(&lawyer_a).await.assert_not_found();

    let firm_b = Firm::factory().create().await?;
    let user_b = User::factory().create().await?;
    add_member(&firm_b, &user_b, seeded_profile("Administrator").await?.id).await?;
    app.post(&path).acting_as(&user_b).await.assert_not_found();

    app.post(&path).acting_as(&admin_a).await.assert_redirect();
    assert!(InAppNotification::find_or_fail(notif.id).await?.read_at.is_some());
    Ok(())
}

#[laravel::test(app = app::testing::create)]
async fn mark_all_read_only_marks_current_users_notifications(app: Application) -> laravel::Result<()> {
    let firm = seeded_firm().await?;
    let admin = seeded_user(ADMIN_EMAIL).await?;
    let lawyer = seeded_user(LAWYER_EMAIL).await?;

    let n_admin = InAppNotification::notify(firm.id, admin.id, "test", "A", "B", None).await?;
    let n_lawyer = InAppNotification::notify(firm.id, lawyer.id, "test", "C", "D", None).await?;

    app.post("/erp/notificacoes/ler-todas")
        .acting_as(&lawyer)
        .await
        .assert_redirect();

    assert!(InAppNotification::find_or_fail(n_lawyer.id).await?.read_at.is_some());
    assert!(InAppNotification::find_or_fail(n_admin.id).await?.read_at.is_none());
    Ok(())
}

fn prefs_payload(mode: &str, soft: i32, fatal: i32, hours: i32, stagnation: bool) -> serde_json::Value {
    json!({
        "delivery_mode": mode,
        "deadline_soft_lead_days": soft,
        "deadline_fatal_lead_days": fatal,
        "hearing_lead_hours": hours,
        "notify_publication_reviews": true,
        "notify_stagnation_alerts": stagnation,
        "notify_deadline_workflow": true,
        "notify_deadline_reminders": true,
        "notify_calendar_proposals": true,
        "notify_hearings": true
    })
}

#[laravel::test(app = app::testing::create)]
async fn update_preferences_validates_bounds_and_persists(app: Application) -> laravel::Result<()> {
    let firm = seeded_firm().await?;
    let lawyer = seeded_user(LAWYER_EMAIL).await?;

    app.put("/erp/notificacoes/preferencias")
        .acting_as(&lawyer)
        .json(prefs_payload("invalid_mode", 3, 2, 24, true))
        .await
        .assert_unprocessable();

    app.put("/erp/notificacoes/preferencias")
        .acting_as(&lawyer)
        .json(prefs_payload("daily_digest", 5, 4, 48, false))
        .await
        .assert_redirect();

    let prefs = app::services::notifications::preferences_for_user(firm.id, lawyer.id).await?;
    assert_eq!(prefs.delivery_mode, "daily_digest");
    assert_eq!(prefs.deadline_soft_lead_days, 5);
    assert_eq!(prefs.deadline_fatal_lead_days, 4);
    assert_eq!(prefs.hearing_lead_hours, 48);
    assert!(!prefs.notify_stagnation_alerts);
    Ok(())
}
