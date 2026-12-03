//! Stagnation alerts (#31): the "Processos parados" page, dismissals, the rules page and the dashboard widget.
//! Permissions, sealed cases and tenancy. The job itself is in `tests/stagnation_job.rs`.

use app::models::{
    ActivityLog, Firm, FirmUser, LegalCase, Permission, Profile, ProfilePermission, StagnationAlert, StagnationRule,
    User,
};
use app::seeders;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::civil;
use serde_json::Value;

struct Fixture {
    firm_a: Firm,
    firm_b: Firm,
    admin_a: User,
    admin_b: User,
    lawyer: User,
    viewer: User,
    case_mine: LegalCase,
    case_other: LegalCase,
    sealed: LegalCase,
    alert_mine: StagnationAlert,
    alert_other: StagnationAlert,
    alert_sealed: StagnationAlert,
    alert_b: StagnationAlert,
}

async fn seed(app: &Application) -> laravel::Result<Fixture> {
    app.seed(seeders::database).await;
    let firm_a = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first()
        .await?
        .expect("seeded firm");
    let admin_a = seeded_user("admin@gammarogoncalves.com.br").await?;

    let firm_b = create!(Firm::factory() {
        name: "Outro Escritório",
        slug: "outro-escritorio",
    })
    .await?;
    let admin_profile = Profile::query()
        .filter(Profile::name.eq("Administrator"))
        .first()
        .await?
        .expect("seeded profile");
    let admin_b = User::factory().create().await?;
    add_member(&firm_b, &admin_b, admin_profile.id).await?;

    // A lawyer who may view cases but not manage them, and a viewer with the same permissions.
    let lawyer = member_with_permissions(&firm_a, &["law.cases.view"]).await?;
    let viewer = member_with_permissions(&firm_a, &["law.cases.view"]).await?;

    let case_mine = create!(LegalCase::factory() {
        firm_id: firm_a.id,
        title: "Ação de cobrança parada",
        practice_area: Some("direito-do-trabalho".to_string()),
        responsible_user_id: Some(lawyer.id),
    })
    .await?;
    let case_other = create!(LegalCase::factory() {
        firm_id: firm_a.id,
        title: "Ação revisional parada",
        practice_area: Some("direito-tributario".to_string()),
        responsible_user_id: Some(admin_a.id),
    })
    .await?;
    let mut sealed = create!(LegalCase::factory() {
        firm_id: firm_a.id,
        title: "Divórcio litigioso sigiloso",
        responsible_user_id: Some(lawyer.id),
    })
    .await?;
    sealed.seal(admin_a.id).await?;
    let case_b = create!(LegalCase::factory() {
        firm_id: firm_b.id,
        title: "Caso do outro escritório",
    })
    .await?;

    let alert_mine = alert(&case_mine, 75).await?;
    let alert_other = alert(&case_other, 90).await?;
    let alert_sealed = alert(&sealed, 80).await?;
    let alert_b = alert(&case_b, 100).await?;

    Ok(Fixture {
        firm_a,
        firm_b,
        admin_a,
        admin_b,
        lawyer,
        viewer,
        case_mine,
        case_other,
        sealed,
        alert_mine,
        alert_other,
        alert_sealed,
        alert_b,
    })
}

async fn alert(case: &LegalCase, days: i32) -> laravel::Result<StagnationAlert> {
    create!(StagnationAlert::factory() {
        firm_id: case.firm_id,
        legal_case_id: case.id,
        responsible_user_id: case.responsible_user_id,
        last_movement_on: civil::date(2026, 1, 5),
        days_without_movement: days,
        threshold_days: 60,
    })
    .await
}

async fn seeded_user(email: &str) -> laravel::Result<User> {
    Ok(User::query()
        .filter(User::email.eq(email))
        .first()
        .await?
        .expect("seeded user"))
}

async fn add_member(firm: &Firm, user: &User, profile_id: i64) -> laravel::Result<()> {
    create!(FirmUser {
        firm_id: firm.id,
        user_id: user.id,
        profile_id,
        active: true,
    })
    .await?;
    Ok(())
}

async fn member_with_permissions(firm: &Firm, keys: &[&str]) -> laravel::Result<User> {
    let profile = Profile::factory().create().await?;
    for key in keys {
        let permission = Permission::query()
            .filter(Permission::key.eq(*key))
            .first()
            .await?
            .expect("seeded permission");
        create!(ProfilePermission {
            profile_id: profile.id,
            permission_id: permission.id,
        })
        .await?;
    }
    let user = User::factory().create().await?;
    add_member(firm, &user, profile.id).await?;
    Ok(user)
}

fn ids(rows: &[Value]) -> Vec<i64> {
    rows.iter().filter_map(|row| row["id"].as_i64()).collect()
}

fn dismiss_path(alert: &StagnationAlert) -> String {
    format!("/erp/juridico/processos-parados/{}/descarte", alert.id)
}

// --- Page ---------------------------------------------------------------------------------------------------------

#[laravel::test]
async fn the_page_needs_login_and_law_cases_view(app: Application) -> laravel::Result<()> {
    let fx = seed(&app).await?;
    let outsider = member_with_permissions(&fx.firm_a, &["agenda.view"]).await?;

    app.get("/erp/juridico/processos-parados").await.assert_redirect();
    app.get("/erp/juridico/processos-parados")
        .acting_as(&outsider)
        .await
        .assert_forbidden();
    Ok(())
}

#[laravel::test]
async fn mine_lists_the_users_alerts_and_all_lists_every_visible_one(app: Application) -> laravel::Result<()> {
    let fx = seed(&app).await?;

    app.get("/erp/juridico/processos-parados")
        .acting_as(&fx.lawyer)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Erp/Law/Stagnation/Index")
        .equals("filters.scope", "mine")
        .equals("can_manage_rules", false)
        .satisfies("alerts.data", |rows: Vec<Value>| {
            // The sealed case's responsible lawyer was put on its allow-list when it was sealed.
            ids(&rows) == vec![fx.alert_sealed.id, fx.alert_mine.id]
                && rows[0]["case_title"] == "Divórcio litigioso sigiloso"
                && rows[1]["can_dismiss"] == true
        });

    app.get("/erp/juridico/processos-parados?scope=all")
        .acting_as(&fx.admin_a)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("can_manage_rules", true)
        .satisfies("alerts.data", |rows: Vec<Value>| {
            ids(&rows) == vec![fx.alert_other.id, fx.alert_sealed.id, fx.alert_mine.id]
                && rows.iter().all(|row| row["can_dismiss"] == true)
        });

    app.get("/erp/juridico/processos-parados?scope=all&practice_area=direito-tributario")
        .acting_as(&fx.admin_a)
        .await
        .assert_inertia()
        .satisfies("alerts.data", |rows: Vec<Value>| ids(&rows) == vec![fx.alert_other.id]);
    Ok(())
}

#[laravel::test]
async fn sealed_cases_and_other_firms_alerts_are_never_listed(app: Application) -> laravel::Result<()> {
    let fx = seed(&app).await?;

    app.get("/erp/juridico/processos-parados?scope=all")
        .acting_as(&fx.viewer)
        .await
        .assert_inertia()
        .satisfies("alerts.data", |rows: Vec<Value>| {
            let shown = ids(&rows);
            shown == vec![fx.alert_other.id, fx.alert_mine.id]
                && rows.iter().all(|row| row["can_dismiss"] == false)
                && !serde_json::to_string(&rows).unwrap_or_default().contains("Divórcio")
        });

    app.get("/erp/juridico/processos-parados?scope=all")
        .acting_as(&fx.admin_b)
        .await
        .assert_inertia()
        .satisfies("alerts.data", |rows: Vec<Value>| ids(&rows) == vec![fx.alert_b.id]);
    Ok(())
}

#[laravel::test]
async fn the_dashboard_shows_the_users_open_alerts(app: Application) -> laravel::Result<()> {
    let fx = seed(&app).await?;
    let no_cases = member_with_permissions(&fx.firm_a, &["agenda.view"]).await?;

    app.get("/erp")
        .acting_as(&fx.lawyer)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Erp/Dashboard")
        .equals("stagnation_alerts.open_count", 2)
        .satisfies("stagnation_alerts.top", |rows: Vec<Value>| {
            ids(&rows) == vec![fx.alert_sealed.id, fx.alert_mine.id]
        });

    app.get("/erp")
        .acting_as(&fx.viewer)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("stagnation_alerts.open_count", 0);

    app.get("/erp")
        .acting_as(&no_cases)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("stagnation_alerts", Value::Null);
    Ok(())
}

// --- Dismissal ----------------------------------------------------------------------------------------------------

#[laravel::test]
async fn the_responsible_lawyer_dismisses_with_a_reason_and_snooze(app: Application) -> laravel::Result<()> {
    let fx = seed(&app).await?;
    app.travel_to(
        "2026-06-30T18:00:00Z"
            .parse::<laravel::time::Timestamp>()
            .expect("timestamp"),
    );

    app.post(dismiss_path(&fx.alert_mine))
        .acting_as(&fx.lawyer)
        .form([("reason", ""), ("dismissed_until", "")])
        .await
        .assert_invalid_messages(&[("reason", "Informe o motivo do descarte.")]);
    app.post(dismiss_path(&fx.alert_mine))
        .acting_as(&fx.lawyer)
        .form([("reason", "Aguardando sentença"), ("dismissed_until", "2026-06-30")])
        .await
        .assert_invalid_messages(&[("dismissed_until", "A data de retorno deve ser posterior a hoje.")]);

    app.post(dismiss_path(&fx.alert_mine))
        .acting_as(&fx.lawyer)
        .form([("reason", "  Aguardando sentença  "), ("dismissed_until", "2026-08-01")])
        .await
        .assert_redirect();

    let alert = StagnationAlert::find_or_fail(fx.alert_mine.id).await?;
    assert_eq!(alert.status, "dismissed");
    assert_eq!(alert.dismissed_by_id, Some(fx.lawyer.id));
    assert_eq!(alert.dismissed_reason.as_deref(), Some("Aguardando sentença"));
    assert_eq!(alert.dismissed_until, Some(civil::date(2026, 8, 1)));
    assert!(alert.dismissed_at.is_some());

    let log = ActivityLog::query()
        .filter(ActivityLog::action.eq("stagnation_alert.dismissed") & ActivityLog::subject_id.eq(alert.id))
        .first()
        .await?
        .expect("dismissal logged");
    assert_eq!(log.user_id, Some(fx.lawyer.id));
    assert_eq!(log.metadata["legal_case_id"], fx.case_mine.id);
    assert!(
        !log.metadata.to_string().contains("Aguardando"),
        "the reason stays out of the log"
    );

    // A second dismissal is a validation error, not a 500.
    app.post(dismiss_path(&fx.alert_mine))
        .acting_as(&fx.lawyer)
        .form([("reason", "De novo")])
        .await
        .assert_invalid_messages(&[("reason", "Este alerta já foi descartado ou resolvido.")]);
    Ok(())
}

#[laravel::test]
async fn dismissing_needs_manage_or_being_responsible(app: Application) -> laravel::Result<()> {
    let fx = seed(&app).await?;

    // The viewer neither manages cases nor is responsible for the case.
    app.post(dismiss_path(&fx.alert_mine))
        .acting_as(&fx.viewer)
        .form([("reason", "Sem motivo")])
        .await
        .assert_forbidden();
    // The lawyer is not responsible for the admin's case and cannot manage cases.
    app.post(dismiss_path(&fx.alert_other))
        .acting_as(&fx.lawyer)
        .form([("reason", "Sem motivo")])
        .await
        .assert_forbidden();
    // `law.cases.manage` may dismiss any alert it can see.
    app.post(dismiss_path(&fx.alert_mine))
        .acting_as(&fx.admin_a)
        .form([("reason", "Revisado pelo sócio")])
        .await
        .assert_redirect();

    assert_eq!(StagnationAlert::find_or_fail(fx.alert_other.id).await?.status, "open");
    assert_eq!(
        StagnationAlert::find_or_fail(fx.alert_mine.id).await?.status,
        "dismissed"
    );
    Ok(())
}

#[laravel::test]
async fn other_firms_and_sealed_alerts_return_404(app: Application) -> laravel::Result<()> {
    let fx = seed(&app).await?;
    let manager = member_with_permissions(&fx.firm_a, &["law.cases.view", "law.cases.manage"]).await?;

    app.post(dismiss_path(&fx.alert_b))
        .acting_as(&fx.admin_a)
        .form([("reason", "Tentativa")])
        .await
        .assert_not_found();
    app.post(dismiss_path(&fx.alert_sealed))
        .acting_as(&manager)
        .form([("reason", "Tentativa")])
        .await
        .assert_not_found();

    assert_eq!(StagnationAlert::find_or_fail(fx.alert_b.id).await?.status, "open");
    assert_eq!(StagnationAlert::find_or_fail(fx.alert_sealed.id).await?.status, "open");
    assert_eq!(fx.sealed.firm_id, fx.firm_a.id);
    assert_eq!(fx.case_other.firm_id, fx.firm_a.id);
    Ok(())
}

// --- Rules --------------------------------------------------------------------------------------------------------

const RULES: &str = "/erp/juridico/processos-parados/regras";

#[laravel::test]
async fn rules_need_law_stagnation_manage(app: Application) -> laravel::Result<()> {
    let fx = seed(&app).await?;
    let manager = member_with_permissions(&fx.firm_a, &["law.cases.view", "law.cases.manage"]).await?;

    app.get(RULES).acting_as(&manager).await.assert_forbidden();
    app.post(RULES)
        .acting_as(&manager)
        .form([("practice_area", "direito-do-trabalho"), ("days", "30")])
        .await
        .assert_forbidden();

    app.get(RULES)
        .acting_as(&fx.admin_a)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Erp/Law/Stagnation/Rules")
        .satisfies("rules", |rows: Vec<Value>| {
            rows.len() == 1 && rows[0]["practice_area"].is_null() && rows[0]["days"] == 60
        });
    Ok(())
}

#[laravel::test]
async fn admins_add_update_and_delete_area_overrides(app: Application) -> laravel::Result<()> {
    let fx = seed(&app).await?;

    for (days, message) in [
        ("6", "Informe no mínimo 7 dias."),
        ("731", "Informe no máximo 730 dias."),
    ] {
        app.post(RULES)
            .acting_as(&fx.admin_a)
            .form([("practice_area", "direito-do-trabalho"), ("days", days)])
            .await
            .assert_invalid_messages(&[("days", message)]);
    }
    app.post(RULES)
        .acting_as(&fx.admin_a)
        .form([("practice_area", "direito-espacial"), ("days", "30")])
        .await
        .assert_invalid_messages(&[("practice_area", "Selecione uma área válida.")]);
    app.post(RULES)
        .acting_as(&fx.admin_a)
        .form([("practice_area", ""), ("days", "30")])
        .await
        .assert_invalid_messages(&[(
            "practice_area",
            "Já existe uma regra para esta área. Altere a regra existente.",
        )]);

    app.post(RULES)
        .acting_as(&fx.admin_a)
        .form([("practice_area", "direito-do-trabalho"), ("days", "7")])
        .await
        .assert_redirect();
    let rule = StagnationRule::query()
        .filter(StagnationRule::firm_id.eq(fx.firm_a.id) & StagnationRule::practice_area.eq("direito-do-trabalho"))
        .first()
        .await?
        .expect("override created");
    assert_eq!(rule.days, 7);

    app.put(format!("{RULES}/{}", rule.id))
        .acting_as(&fx.admin_a)
        .form([("days", "730")])
        .await
        .assert_redirect();
    assert_eq!(StagnationRule::find_or_fail(rule.id).await?.days, 730);

    app.delete(format!("{RULES}/{}", rule.id))
        .acting_as(&fx.admin_a)
        .await
        .assert_redirect();
    assert!(StagnationRule::find(rule.id).await?.is_none());

    let actions: Vec<String> = ActivityLog::query()
        .filter(ActivityLog::subject_type.eq("StagnationRule") & ActivityLog::subject_id.eq(rule.id))
        .order_by(ActivityLog::id.asc())
        .get()
        .await?
        .into_iter()
        .map(|log| log.action)
        .collect();
    assert_eq!(
        actions,
        [
            "stagnation_rule.created",
            "stagnation_rule.updated",
            "stagnation_rule.deleted"
        ]
    );
    Ok(())
}

#[laravel::test]
async fn another_firms_rules_return_404(app: Application) -> laravel::Result<()> {
    let fx = seed(&app).await?;
    let foreign = create!(StagnationRule {
        firm_id: fx.firm_b.id,
        practice_area: None::<String>,
        days: 90,
    })
    .await?;

    app.put(format!("{RULES}/{}", foreign.id))
        .acting_as(&fx.admin_a)
        .form([("days", "30")])
        .await
        .assert_not_found();
    app.delete(format!("{RULES}/{}", foreign.id))
        .acting_as(&fx.admin_a)
        .await
        .assert_not_found();
    app.get(RULES)
        .acting_as(&fx.admin_a)
        .await
        .assert_inertia()
        .satisfies("rules", |rows: Vec<Value>| {
            rows.iter().all(|row| row["id"] != foreign.id)
        });

    assert_eq!(StagnationRule::find_or_fail(foreign.id).await?.days, 90);
    Ok(())
}
