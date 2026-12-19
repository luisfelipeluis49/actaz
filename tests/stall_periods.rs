//! Statutory stall periods (#106; #81 round 2, G3): the sweep opens legal alerts on top of the firm's own
//! threshold (#31), the case page edits the fields and shows the dates, and alerts never change the case.
//! Spec: `docs/domain/stagnation-alerts.md` §9. Date rules are unit-tested in `src/services/stall_periods.rs`.

use app::models::{
    ActivityLog, Firm, FirmUser, LegalCase, Permission, Profile, ProfilePermission, StagnationAlert, StagnationRule,
    User,
};
use app::services::stagnation;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::{Timestamp, civil};
use serde_json::{Value, json};

const CREATED: &str = "2025-01-06T15:00:00Z";

fn instant(text: &str) -> Timestamp {
    text.parse().expect("valid timestamp")
}

fn date(text: &str) -> civil::Date {
    text.parse().expect("valid date")
}

struct Fixture {
    firm: Firm,
    admin: User,
    lawyer: User,
}

async fn seed() -> laravel::Result<Fixture> {
    let firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first()
        .await?
        .expect("seeded firm");
    // Statutory alerts do not depend on the firm's own thresholds (#31): remove them.
    for rule in StagnationRule::query()
        .filter(StagnationRule::firm_id.eq(firm.id))
        .get()
        .await?
    {
        rule.delete().await?;
    }
    let admin = User::query()
        .filter(User::email.eq("admin@gammarogoncalves.com.br"))
        .first()
        .await?
        .expect("seeded admin");
    let lawyer = member_with_permissions(&firm, &["law.cases.view"]).await?;
    Ok(Fixture { firm, admin, lawyer })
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
    create!(FirmUser {
        firm_id: firm.id,
        user_id: user.id,
        profile_id: profile.id,
        active: true,
    })
    .await?;
    Ok(user)
}

async fn knowledge_case(firm: &Firm, title: &str) -> laravel::Result<LegalCase> {
    create!(LegalCase::factory() {
        firm_id: firm.id,
        title: title,
        phase: Some("knowledge".to_string()),
        created_at: instant(CREATED),
        updated_at: instant(CREATED),
    })
    .await
}

async fn enforcement_case(firm: &Firm, kind: &str, milestone: &str, status: &str) -> laravel::Result<LegalCase> {
    create!(LegalCase::factory() {
        firm_id: firm.id,
        title: "Execução fiscal de teste",
        status: status,
        phase: Some("enforcement".to_string()),
        enforcement_kind: Some(kind.to_string()),
        unsuccessful_attempt_known_on: Some(date(milestone)),
        opened_on: Some(date("2024-02-01")),
        created_at: instant(CREATED),
        updated_at: instant(CREATED),
    })
    .await
}

async fn open_alerts(case: &LegalCase) -> laravel::Result<Vec<StagnationAlert>> {
    StagnationAlert::query()
        .filter(StagnationAlert::legal_case_id.eq(case.id) & StagnationAlert::status.eq("open"))
        .order_by(StagnationAlert::id.asc())
        .get()
        .await
}

fn kinds(alerts: &[StagnationAlert]) -> Vec<(String, Option<String>)> {
    alerts.iter().map(|a| (a.kind.clone(), a.stage.clone())).collect()
}

fn stall_url(case: &LegalCase) -> String {
    format!("/erp/juridico/cases/{}/prazos-legais-paralisacao", case.id)
}

// --- The sweep ---------------------------------------------------------------------------------------------------

#[laravel::test]
async fn art_485_ii_alerts_at_300_then_365_days_without_a_firm_rule(_: Application) -> laravel::Result<()> {
    let fx = seed().await?;
    let case = knowledge_case(&fx.firm, "Ação parada").await?;
    // Last movement: 06/01/2025 (its registration). 300 days later is 02/11/2025; 365 days is 06/01/2026.

    stagnation::sweep(instant("2025-11-01T18:00:00Z")).await?;
    assert!(open_alerts(&case).await?.is_empty());

    stagnation::sweep(instant("2025-11-02T18:00:00Z")).await?;
    let alerts = open_alerts(&case).await?;
    assert_eq!(kinds(&alerts), vec![("cpc_485_ii".into(), Some("300".into()))]);
    assert_eq!(alerts[0].legal_date, Some(date("2026-01-06")));
    assert_eq!(alerts[0].last_movement_on, date("2025-01-06"));

    // Idempotent on the same day.
    let again = stagnation::sweep(instant("2025-11-02T19:00:00Z")).await?;
    assert_eq!((again.opened, again.resolved), (0, 0));

    stagnation::sweep(instant("2026-01-06T18:00:00Z")).await?;
    let alerts = open_alerts(&case).await?;
    assert_eq!(kinds(&alerts), vec![("cpc_485_ii".into(), Some("365".into()))]);
    let resolved = StagnationAlert::query()
        .filter(StagnationAlert::legal_case_id.eq(case.id) & StagnationAlert::status.eq("resolved"))
        .count()
        .await?;
    assert_eq!(resolved, 1, "the 300-day alert is resolved as next_stage");

    // Alerts never change the case.
    let fresh = LegalCase::find_or_fail(case.id).await?;
    assert_eq!(fresh.status, "active");
    assert_eq!(fresh.updated_at, case.updated_at);
    Ok(())
}

#[laravel::test]
async fn a_dismissal_silences_only_its_own_stage(_: Application) -> laravel::Result<()> {
    let fx = seed().await?;
    let case = knowledge_case(&fx.firm, "Ação parada").await?;

    stagnation::sweep(instant("2025-11-02T18:00:00Z")).await?;
    let mut alert = open_alerts(&case).await?.remove(0);
    update!(alert {
        status: "dismissed",
        dismissed_reason: Some("Aguardando perícia".to_string()),
    })
    .await?;

    let report = stagnation::sweep(instant("2025-12-01T18:00:00Z")).await?;
    assert_eq!(report.suppressed, 1);
    assert!(open_alerts(&case).await?.is_empty());

    stagnation::sweep(instant("2026-01-06T18:00:00Z")).await?;
    assert_eq!(
        kinds(&open_alerts(&case).await?),
        vec![("cpc_485_ii".into(), Some("365".into()))]
    );
    Ok(())
}

#[laravel::test]
async fn art_485_iii_alerts_while_an_act_is_pending_on_the_plaintiff(_: Application) -> laravel::Result<()> {
    let fx = seed().await?;
    let mut case = knowledge_case(&fx.firm, "Ação com diligência pendente").await?;
    update!(case {
        plaintiff_pending_since: Some(date("2025-03-01")),
    })
    .await?;

    stagnation::sweep(instant("2025-03-21T18:00:00Z")).await?;
    assert_eq!(
        kinds(&open_alerts(&case).await?),
        vec![("cpc_485_iii".into(), Some("20".into()))]
    );
    stagnation::sweep(instant("2025-03-31T18:00:00Z")).await?;
    assert_eq!(
        kinds(&open_alerts(&case).await?),
        vec![("cpc_485_iii".into(), Some("30".into()))]
    );

    // The lawyer clears the pending act: the alert resolves.
    update!(case {
        plaintiff_pending_since: None,
    })
    .await?;
    stagnation::sweep(instant("2025-04-01T18:00:00Z")).await?;
    assert!(open_alerts(&case).await?.is_empty());
    Ok(())
}

#[laravel::test]
async fn enforcement_alerts_run_on_suspended_and_archived_cases_and_ignore_movement(
    _: Application,
) -> laravel::Result<()> {
    let fx = seed().await?;
    // The issue's example: milestone 08/03/2027, end of suspension 08/03/2028, prescription 08/03/2033 (N = 5).
    let suspended = enforcement_case(&fx.firm, "tax_enforcement", "2027-03-08", "suspended").await?;
    let archived = enforcement_case(&fx.firm, "tax_enforcement", "2027-03-08", "archived").await?;
    let closed = enforcement_case(&fx.firm, "tax_enforcement", "2027-03-08", "closed").await?;

    stagnation::sweep(instant("2028-02-01T18:00:00Z")).await?;
    let alerts = open_alerts(&suspended).await?;
    assert_eq!(
        kinds(&alerts),
        vec![("enforcement_suspension".into(), Some("330".into()))]
    );
    assert_eq!(alerts[0].legal_date, Some(date("2028-03-08")));
    assert_eq!(open_alerts(&archived).await?.len(), 1);
    assert!(open_alerts(&closed).await?.is_empty());

    assert_movement_does_not_end_the_alert(&fx, &suspended).await?;

    // 180 days before 08/03/2033 is 09/09/2032.
    stagnation::sweep(instant("2032-09-09T18:00:00Z")).await?;
    let alerts = open_alerts(&suspended).await?;
    assert!(kinds(&alerts).contains(&("intercurrent_prescription".into(), Some("180".into()))));
    let prescription = alerts.iter().find(|a| a.kind == "intercurrent_prescription").unwrap();
    assert_eq!(prescription.legal_date, Some(date("2033-03-08")));

    // Never touches the case.
    assert_eq!(LegalCase::find_or_fail(suspended.id).await?.status, "suspended");
    Ok(())
}

/// Movement in the case (an edit logged on the case) does not end an enforcement alert.
async fn assert_movement_does_not_end_the_alert(fx: &Fixture, suspended: &LegalCase) -> laravel::Result<()> {
    app::models::record_activity(
        Some(fx.firm.id),
        Some(fx.admin.id),
        "legal_case.updated",
        Some("LegalCase"),
        Some(suspended.id),
        json!({}),
    )
    .await?;
    stagnation::sweep(instant("2028-03-08T18:00:00Z")).await?;
    assert_eq!(
        kinds(&open_alerts(suspended).await?),
        vec![("enforcement_suspension".into(), Some("end".into()))]
    );
    Ok(())
}

#[laravel::test]
async fn art_921_cases_started_before_lei_14195_get_no_alerts(app: Application) -> laravel::Result<()> {
    let fx = seed().await?;
    let mut case = enforcement_case(&fx.firm, "execution", "2027-03-08", "active").await?;
    update!(case {
        opened_on: Some(date("2020-05-04")),
        prescription_years: Some(5),
    })
    .await?;

    stagnation::sweep(instant("2028-03-08T18:00:00Z")).await?;
    assert!(open_alerts(&case).await?.is_empty());

    app.get(format!("/erp/juridico/cases/{}", case.id))
        .acting_as(&fx.admin)
        .await
        .assert_inertia()
        .equals("stall_periods.notes.0", "before_lei_14195")
        .equals("stall_periods.dates.suspension_end", "2028-03-08")
        .equals("stall_periods.dates.prescription", "2033-03-08");
    Ok(())
}

#[laravel::test]
async fn alert_logs_hold_no_case_text(app: Application) -> laravel::Result<()> {
    let fx = seed().await?;
    let mut case = knowledge_case(&fx.firm, "Divórcio sigiloso de teste").await?;
    case.seal(fx.admin.id).await?;

    stagnation::sweep(instant("2025-11-02T18:00:00Z")).await?;
    let alerts = open_alerts(&case).await?;
    assert_eq!(alerts.len(), 1);
    let log = ActivityLog::query()
        .filter(ActivityLog::action.eq("stagnation_alert.opened") & ActivityLog::subject_id.eq(alerts[0].id))
        .first()
        .await?
        .expect("logged");
    assert_eq!(log.metadata["kind"], "cpc_485_ii");
    assert!(!log.metadata.to_string().contains("Divórcio"));

    // A member who is not on the sealed case's allow-list never sees the alert (#28).
    let page = app
        .get("/erp/juridico/processos-parados?scope=all")
        .acting_as(&fx.lawyer)
        .await;
    let rows: Vec<Value> = page
        .assert_inertia()
        .prop("alerts.data")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert!(rows.iter().all(|r| r["legal_case_id"].as_i64() != Some(case.id)));
    Ok(())
}

// --- Editing the fields ------------------------------------------------------------------------------------------

#[laravel::test]
async fn the_case_page_edits_the_fields_and_it_is_not_movement(app: Application) -> laravel::Result<()> {
    let fx = seed().await?;
    let case = knowledge_case(&fx.firm, "Execução de título").await?;
    app.travel_to(instant("2026-06-30T18:00:00Z"));

    app.put(stall_url(&case))
        .acting_as(&fx.admin)
        .json(json!({
            "enforcement_kind": "execution",
            "unsuccessful_attempt_known_on": "2026-03-08",
            "prescription_years": 3,
            "plaintiff_pending_since": null,
        }))
        .await
        .assert_redirect();

    let fresh = LegalCase::find_or_fail(case.id).await?;
    assert_eq!(fresh.enforcement_kind.as_deref(), Some("execution"));
    assert_eq!(fresh.unsuccessful_attempt_known_on, Some(date("2026-03-08")));
    assert_eq!(fresh.prescription_years, Some(3));
    assert_eq!(fresh.status, "active");

    let log = ActivityLog::query()
        .filter(ActivityLog::action.eq("legal_case.stall_periods_updated") & ActivityLog::subject_id.eq(case.id))
        .first()
        .await?
        .expect("logged");
    assert_eq!(log.metadata["fields"][0], "enforcement_kind");

    // Recording the milestone is bookkeeping: the last movement is still the registration.
    let last = stagnation::last_movement_on(fx.firm.id, case.id, instant("2026-06-30T18:00:00Z")).await?;
    assert_eq!(last, Some(date("2025-01-06")));

    assert_milestone_is_dropped_without_an_enforcement_kind(&app, &fx, &case).await
}

/// Without an enforcement kind, the milestone and N are dropped.
async fn assert_milestone_is_dropped_without_an_enforcement_kind(
    app: &Application,
    fx: &Fixture,
    case: &LegalCase,
) -> laravel::Result<()> {
    app.put(stall_url(case))
        .acting_as(&fx.admin)
        .json(json!({
            "enforcement_kind": null,
            "unsuccessful_attempt_known_on": "2026-03-08",
            "prescription_years": 3,
            "plaintiff_pending_since": "2026-06-01",
        }))
        .await
        .assert_redirect();
    let fresh = LegalCase::find_or_fail(case.id).await?;
    assert_eq!(fresh.unsuccessful_attempt_known_on, None);
    assert_eq!(fresh.prescription_years, None);
    assert_eq!(fresh.plaintiff_pending_since, Some(date("2026-06-01")));
    Ok(())
}

#[laravel::test]
async fn validation_messages_are_pt_br(app: Application) -> laravel::Result<()> {
    let fx = seed().await?;
    let case = knowledge_case(&fx.firm, "Ação").await?;
    app.travel_to(instant("2026-06-30T18:00:00Z"));

    app.put(stall_url(&case))
        .acting_as(&fx.admin)
        .json(json!({ "enforcement_kind": "outra" }))
        .await
        .assert_invalid_messages(&[("enforcement_kind", "Escolha um tipo de execução válido.")]);
    app.put(stall_url(&case))
        .acting_as(&fx.admin)
        .json(json!({ "enforcement_kind": "execution", "unsuccessful_attempt_known_on": "2026-07-01" }))
        .await
        .assert_invalid_messages(&[("unsuccessful_attempt_known_on", "A data não pode estar no futuro.")]);
    app.put(stall_url(&case))
        .acting_as(&fx.admin)
        .json(json!({ "enforcement_kind": "execution", "prescription_years": 0 }))
        .await
        .assert_invalid_messages(&[(
            "prescription_years",
            "O prazo de prescrição deve ser de pelo menos 1 ano.",
        )]);
    Ok(())
}

#[laravel::test]
async fn editing_needs_manage_and_other_firms_get_404(app: Application) -> laravel::Result<()> {
    let fx = seed().await?;
    let case = knowledge_case(&fx.firm, "Ação").await?;
    let body = json!({ "enforcement_kind": "execution" });

    app.put(stall_url(&case))
        .acting_as(&fx.lawyer)
        .json(body.clone())
        .await
        .assert_forbidden();

    let other = create!(Firm::factory() {
        name: "Outro Escritório",
        slug: "outro-escritorio",
    })
    .await?;
    let admin_profile = Profile::query()
        .filter(Profile::name.eq("Administrator"))
        .first()
        .await?
        .expect("seeded profile");
    let outsider = User::factory().create().await?;
    create!(FirmUser {
        firm_id: other.id,
        user_id: outsider.id,
        profile_id: admin_profile.id,
        active: true,
    })
    .await?;
    app.put(stall_url(&case))
        .acting_as(&outsider)
        .json(body)
        .await
        .assert_not_found();
    assert_eq!(LegalCase::find_or_fail(case.id).await?.enforcement_kind, None);
    Ok(())
}
