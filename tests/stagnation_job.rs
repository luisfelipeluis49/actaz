//! Stagnation alerts (#31): the movement definition, thresholds and the daily job. Spec:
//! `docs/domain/stagnation-alerts.md`. HTTP pages and dismissals are in `tests/stagnation_alerts.rs`.

use app::jobs::DetectStagnation;
use app::models::{
    ActivityLog, Appointment, Deadline, ExpertExamination, Firm, Hearing, LegalCase, Publication, StagnationAlert,
    StagnationRule, Task, record_activity,
};
use app::seeders;
use app::services::stagnation::{self, SweepReport, last_movement_on};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::{Timestamp, civil};
use serde_json::json;

/// "Now" for every test: 15:00 in São Paulo on 30/06/2026.
const NOW: &str = "2026-06-30T18:00:00Z";
/// Cases are registered long before, so their own creation is never the latest movement unless a test says so.
const CASE_CREATED: &str = "2026-01-05T15:00:00Z";

fn instant(text: &str) -> Timestamp {
    text.parse().expect("valid timestamp")
}

fn date(text: &str) -> civil::Date {
    text.parse().expect("valid date")
}

async fn demo_firm(app: &Application) -> laravel::Result<Firm> {
    app.seed(seeders::database).await;
    Ok(Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first()
        .await?
        .expect("seeded firm"))
}

async fn old_case(firm: &Firm, practice_area: Option<&str>) -> laravel::Result<LegalCase> {
    create!(LegalCase::factory() {
        firm_id: firm.id,
        practice_area: practice_area.map(ToString::to_string),
        created_at: instant(CASE_CREATED),
        updated_at: instant(CASE_CREATED),
    })
    .await
}

async fn movement(firm: &Firm, case: &LegalCase) -> laravel::Result<Option<civil::Date>> {
    last_movement_on(firm.id, case.id, instant(NOW)).await
}

async fn sweep_at(at: &str) -> laravel::Result<SweepReport> {
    stagnation::sweep(instant(at)).await
}

async fn alerts_for(case: &LegalCase) -> laravel::Result<Vec<StagnationAlert>> {
    StagnationAlert::query()
        .filter(StagnationAlert::legal_case_id.eq(case.id))
        .order_by(StagnationAlert::id.asc())
        .get()
        .await
}

// --- Movement ----------------------------------------------------------------------------------------------------

#[laravel::test]
async fn a_case_without_anything_else_moved_when_it_was_registered(app: Application) -> laravel::Result<()> {
    let firm = demo_firm(&app).await?;
    let case = old_case(&firm, None).await?;

    assert_eq!(movement(&firm, &case).await?, Some(date("2026-01-05")));
    Ok(())
}

#[laravel::test]
async fn every_source_counts_as_movement(app: Application) -> laravel::Result<()> {
    let firm = demo_firm(&app).await?;
    let at = instant("2026-03-10T15:00:00Z");
    let expected = Some(date("2026-03-10"));

    let case = old_case(&firm, None).await?;
    create!(Publication::factory() {
        firm_id: firm.id,
        legal_case_id: Some(case.id),
        availability_date: date("2026-03-10"),
        status: "matched",
    })
    .await?;
    assert_eq!(movement(&firm, &case).await?, expected, "publication availability date");

    let case = old_case(&firm, None).await?;
    create!(Deadline::factory() {
        firm_id: firm.id,
        legal_case_id: case.id,
        created_at: at,
        updated_at: at,
    })
    .await?;
    assert_eq!(movement(&firm, &case).await?, expected, "deadline created");

    let case = old_case(&firm, None).await?;
    create!(Deadline::factory() {
        firm_id: firm.id,
        legal_case_id: case.id,
        created_at: instant(CASE_CREATED),
        updated_at: instant(CASE_CREATED),
        completed_at: Some(at),
    })
    .await?;
    assert_eq!(movement(&firm, &case).await?, expected, "deadline completed");

    let case = old_case(&firm, None).await?;
    create!(Deadline::factory() {
        firm_id: firm.id,
        legal_case_id: case.id,
        created_at: instant(CASE_CREATED),
        updated_at: instant(CASE_CREATED),
        cancelled_at: Some(at),
    })
    .await?;
    assert_eq!(movement(&firm, &case).await?, expected, "deadline cancelled (#91)");

    let case = old_case(&firm, None).await?;
    create!(Task::factory() {
        firm_id: firm.id,
        legal_case_id: Some(case.id),
        created_at: at,
        updated_at: at,
    })
    .await?;
    assert_eq!(movement(&firm, &case).await?, expected, "task created");

    let case = old_case(&firm, None).await?;
    create!(Task::factory() {
        firm_id: firm.id,
        legal_case_id: Some(case.id),
        status: "done",
        completed_at: Some(at),
        created_at: instant(CASE_CREATED),
        updated_at: instant(CASE_CREATED),
    })
    .await?;
    assert_eq!(movement(&firm, &case).await?, expected, "task completed");

    let case = old_case(&firm, None).await?;
    create!(Appointment::factory() {
        firm_id: firm.id,
        legal_case_id: Some(case.id),
        starts_at: instant("2026-01-06T15:00:00Z"),
        ends_at: instant("2026-01-06T16:00:00Z"),
        created_at: at,
        updated_at: at,
    })
    .await?;
    assert_eq!(movement(&firm, &case).await?, expected, "appointment created");

    let case = old_case(&firm, None).await?;
    create!(Appointment::factory() {
        firm_id: firm.id,
        legal_case_id: Some(case.id),
        starts_at: instant("2026-03-10T14:00:00Z"),
        ends_at: at,
        created_at: instant(CASE_CREATED),
        updated_at: instant(CASE_CREATED),
    })
    .await?;
    assert_eq!(movement(&firm, &case).await?, expected, "appointment held (ended)");

    let case = old_case(&firm, None).await?;
    create!(Hearing::factory() {
        firm_id: firm.id,
        legal_case_id: case.id,
        starts_at: instant("2026-01-07T15:00:00Z"),
        created_at: at,
        updated_at: at,
    })
    .await?;
    assert_eq!(movement(&firm, &case).await?, expected, "hearing created or updated");

    let case = old_case(&firm, None).await?;
    create!(Hearing::factory() {
        firm_id: firm.id,
        legal_case_id: case.id,
        starts_at: at,
        status: "held",
        created_at: instant(CASE_CREATED),
        updated_at: instant(CASE_CREATED),
    })
    .await?;
    assert_eq!(movement(&firm, &case).await?, expected, "hearing held");

    let case = old_case(&firm, None).await?;
    create!(ExpertExamination::factory() {
        firm_id: firm.id,
        legal_case_id: case.id,
        created_at: at,
        updated_at: at,
    })
    .await?;
    assert_eq!(
        movement(&firm, &case).await?,
        expected,
        "expert examination created or updated"
    );

    let case = old_case(&firm, None).await?;
    create!(ExpertExamination::factory() {
        firm_id: firm.id,
        legal_case_id: case.id,
        examination_at: Some(at),
        created_at: instant(CASE_CREATED),
        updated_at: instant(CASE_CREATED),
    })
    .await?;
    assert_eq!(movement(&firm, &case).await?, expected, "expert examination held");

    let case = old_case(&firm, None).await?;
    log_at(
        &firm,
        "legal_case.updated",
        Some("LegalCase"),
        Some(case.id),
        json!({}),
        at,
    )
    .await?;
    assert_eq!(movement(&firm, &case).await?, expected, "activity about the case");

    let case = old_case(&firm, None).await?;
    log_at(
        &firm,
        "publication.linked",
        Some("Publication"),
        Some(999_999),
        json!({ "legal_case_id": case.id }),
        at,
    )
    .await?;
    assert_eq!(
        movement(&firm, &case).await?,
        expected,
        "activity with legal_case_id metadata"
    );

    Ok(())
}

async fn log_at(
    firm: &Firm,
    action: &str,
    subject_type: Option<&str>,
    subject_id: Option<i64>,
    metadata: serde_json::Value,
    at: Timestamp,
) -> laravel::Result<()> {
    let mut log = record_activity(Some(firm.id), None, action, subject_type, subject_id, metadata).await?;
    update!(log { created_at: at }).await?;
    Ok(())
}

#[laravel::test]
async fn future_moments_and_own_alert_logs_are_not_movement(app: Application) -> laravel::Result<()> {
    let firm = demo_firm(&app).await?;
    let case = old_case(&firm, None).await?;
    let old = instant(CASE_CREATED);

    // A hearing scheduled for July and an appointment that hasn't ended yet: not movement before they happen.
    create!(Hearing::factory() {
        firm_id: firm.id,
        legal_case_id: case.id,
        starts_at: instant("2026-07-20T15:00:00Z"),
        status: "held",
        created_at: old,
        updated_at: old,
    })
    .await?;
    create!(Appointment::factory() {
        firm_id: firm.id,
        legal_case_id: Some(case.id),
        starts_at: instant("2026-07-21T15:00:00Z"),
        ends_at: instant("2026-07-21T16:00:00Z"),
        created_at: old,
        updated_at: old,
    })
    .await?;
    // The alert module's own logs carry the case id but are not movement.
    log_at(
        &firm,
        "stagnation_alert.dismissed",
        Some("StagnationAlert"),
        Some(1),
        json!({ "legal_case_id": case.id }),
        instant("2026-06-29T15:00:00Z"),
    )
    .await?;
    // Another firm's activity about the same id is never read.
    let other = create!(Firm::factory() { slug: "outra" }).await?;
    log_at(
        &other,
        "legal_case.updated",
        Some("LegalCase"),
        Some(case.id),
        json!({}),
        instant("2026-06-29T15:00:00Z"),
    )
    .await?;

    assert_eq!(movement(&firm, &case).await?, Some(date("2026-01-05")));
    assert_eq!(last_movement_on(other.id, case.id, instant(NOW)).await?, None);
    Ok(())
}

#[laravel::test]
async fn movement_dates_are_sao_paulo_dates(app: Application) -> laravel::Result<()> {
    let firm = demo_firm(&app).await?;
    let case = old_case(&firm, None).await?;

    // 01:30 UTC on 11/03 is still 22:30 on 10/03 in São Paulo (UTC-3).
    log_at(
        &firm,
        "legal_case.updated",
        Some("LegalCase"),
        Some(case.id),
        json!({}),
        instant("2026-03-11T01:30:00Z"),
    )
    .await?;

    assert_eq!(movement(&firm, &case).await?, Some(date("2026-03-10")));
    Ok(())
}

// --- Thresholds and the job --------------------------------------------------------------------------------------

/// A case whose last movement is `on` (a São Paulo date, set through an activity at 15:00 UTC).
async fn case_moved_on(firm: &Firm, practice_area: Option<&str>, on: &str) -> laravel::Result<LegalCase> {
    let case = old_case(firm, practice_area).await?;
    log_at(
        firm,
        "legal_case.updated",
        Some("LegalCase"),
        Some(case.id),
        json!({}),
        instant(&format!("{on}T15:00:00Z")),
    )
    .await?;
    Ok(case)
}

#[laravel::test]
async fn the_firm_default_alerts_from_the_threshold_day_on(app: Application) -> laravel::Result<()> {
    let firm = demo_firm(&app).await?;
    // Seeded default: 60 days. 30/06 minus 60 days is 01/05; 02/05 is only 59 days.
    let exactly = case_moved_on(&firm, None, "2026-05-01").await?;
    let one_short = case_moved_on(&firm, None, "2026-05-02").await?;

    let report = sweep_at(NOW).await?;
    assert_eq!(report.opened, 1);

    let alerts = alerts_for(&exactly).await?;
    assert_eq!(alerts.len(), 1);
    let alert = &alerts[0];
    assert_eq!(alert.status, "open");
    assert_eq!(alert.firm_id, firm.id);
    assert_eq!(alert.last_movement_on, date("2026-05-01"));
    assert_eq!(alert.days_without_movement, 60);
    assert_eq!(alert.threshold_days, 60);
    assert!(alerts_for(&one_short).await?.is_empty());
    Ok(())
}

#[laravel::test]
async fn a_practice_area_override_beats_the_firm_default(app: Application) -> laravel::Result<()> {
    let firm = demo_firm(&app).await?;
    create!(StagnationRule {
        firm_id: firm.id,
        practice_area: Some("direito-do-trabalho".to_string()),
        days: 30,
    })
    .await?;
    create!(StagnationRule {
        firm_id: firm.id,
        practice_area: Some("direito-tributario".to_string()),
        days: 90,
    })
    .await?;
    let labour = case_moved_on(&firm, Some("direito-do-trabalho"), "2026-05-31").await?;
    let tax = case_moved_on(&firm, Some("direito-tributario"), "2026-04-02").await?;
    let civil_law = case_moved_on(&firm, Some("direito-do-consumidor"), "2026-05-01").await?;

    sweep_at(NOW).await?;

    let labour_alerts = alerts_for(&labour).await?;
    assert_eq!(labour_alerts.len(), 1, "30-day override: 30 days without movement");
    assert_eq!(labour_alerts[0].threshold_days, 30);
    assert!(alerts_for(&tax).await?.is_empty(), "90-day override: only 89 days");
    let default_alerts = alerts_for(&civil_law).await?;
    assert_eq!(default_alerts.len(), 1, "no override: firm default");
    assert_eq!(default_alerts[0].threshold_days, 60);
    Ok(())
}

#[laravel::test]
async fn without_any_rule_a_firm_gets_no_alerts(app: Application) -> laravel::Result<()> {
    demo_firm(&app).await?;
    let other = create!(Firm::factory() { slug: "sem-regras" }).await?;
    let case = case_moved_on(&other, None, "2025-01-01").await?;

    sweep_at(NOW).await?;

    assert!(alerts_for(&case).await?.is_empty());
    Ok(())
}

#[laravel::test]
async fn only_active_cases_alert(app: Application) -> laravel::Result<()> {
    let firm = demo_firm(&app).await?;
    let mut suspended = case_moved_on(&firm, None, "2026-01-10").await?;
    update!(suspended { status: "suspended" }).await?;

    sweep_at(NOW).await?;

    assert!(alerts_for(&suspended).await?.is_empty());
    Ok(())
}

#[laravel::test]
async fn the_job_is_idempotent_and_keeps_its_alert_open(app: Application) -> laravel::Result<()> {
    let firm = demo_firm(&app).await?;
    let mut case = case_moved_on(&firm, None, "2026-05-01").await?;
    let lawyer = app::models::User::factory().create().await?;
    update!(case {
        responsible_user_id: Some(lawyer.id)
    })
    .await?;

    app.travel_to(instant(NOW));
    app.job(DetectStagnation).await.assert_succeeded();
    app.job(DetectStagnation).await.assert_succeeded();

    let alerts = alerts_for(&case).await?;
    assert_eq!(alerts.len(), 1, "one open alert per case");
    assert_eq!(alerts[0].responsible_user_id, Some(lawyer.id));

    // The next day the alert stays open and only its day count moves; its own log is not movement.
    let report = sweep_at("2026-07-01T18:00:00Z").await?;
    assert_eq!(
        report,
        SweepReport {
            refreshed: 1,
            ..SweepReport::default()
        }
    );
    let alerts = alerts_for(&case).await?;
    assert_eq!(alerts.len(), 1);
    assert_eq!(alerts[0].status, "open");
    assert_eq!(alerts[0].days_without_movement, 61);

    let opened = ActivityLog::query()
        .filter(ActivityLog::action.eq("stagnation_alert.opened") & ActivityLog::subject_id.eq(alerts[0].id))
        .count()
        .await?;
    assert_eq!(opened, 1);

    let case = LegalCase::find_or_fail(case.id).await?;
    assert_eq!(case.status, "active", "an alert never changes the case");
    Ok(())
}

#[laravel::test]
async fn movement_resolves_the_open_alert(app: Application) -> laravel::Result<()> {
    let firm = demo_firm(&app).await?;
    let case = case_moved_on(&firm, None, "2026-05-01").await?;
    sweep_at(NOW).await?;

    create!(Task::factory() {
        firm_id: firm.id,
        legal_case_id: Some(case.id),
        created_at: instant("2026-07-01T13:00:00Z"),
        updated_at: instant("2026-07-01T13:00:00Z"),
    })
    .await?;
    let report = sweep_at("2026-07-01T18:00:00Z").await?;

    assert_eq!(report.resolved, 1);
    assert_eq!(report.opened, 0);
    let alerts = alerts_for(&case).await?;
    assert_eq!(alerts.len(), 1);
    assert_eq!(alerts[0].status, "resolved");
    assert!(alerts[0].resolved_at.is_some());

    let log = ActivityLog::query()
        .filter(ActivityLog::action.eq("stagnation_alert.resolved") & ActivityLog::subject_id.eq(alerts[0].id))
        .first()
        .await?
        .expect("resolution logged");
    assert_eq!(log.metadata["reason"], "movement");
    assert_eq!(log.metadata["legal_case_id"], case.id);
    Ok(())
}

#[laravel::test]
async fn closing_the_case_or_raising_the_threshold_resolves_the_alert(app: Application) -> laravel::Result<()> {
    let firm = demo_firm(&app).await?;
    let mut closed = case_moved_on(&firm, None, "2026-04-01").await?;
    let raised = case_moved_on(&firm, None, "2026-04-01").await?;
    sweep_at(NOW).await?;

    // Closing the case is itself logged as movement in the app; here only the status changes.
    update!(closed { status: "closed" }).await?;
    let mut rule = StagnationRule::query()
        .filter(StagnationRule::firm_id.eq(firm.id))
        .first()
        .await?
        .expect("seeded rule");
    update!(rule { days: 365 }).await?;
    sweep_at(NOW).await?;

    assert_eq!(alerts_for(&closed).await?[0].status, "resolved");
    assert_eq!(alerts_for(&raised).await?[0].status, "resolved");
    Ok(())
}

#[laravel::test]
async fn a_dismissed_alert_does_not_come_back_until_movement(app: Application) -> laravel::Result<()> {
    let firm = demo_firm(&app).await?;
    let case = case_moved_on(&firm, None, "2026-05-01").await?;
    sweep_at(NOW).await?;
    let mut alert = alerts_for(&case).await?.remove(0);
    update!(alert {
        status: "dismissed",
        dismissed_reason: Some("Aguardando sentença".to_string()),
    })
    .await?;

    let report = sweep_at("2026-08-30T18:00:00Z").await?;
    assert_eq!(report.suppressed, 1);
    assert_eq!(alerts_for(&case).await?.len(), 1, "still only the dismissed alert");

    // Movement on 01/09, then 60 more days without any: a new alert opens.
    log_at(
        &firm,
        "legal_case.updated",
        Some("LegalCase"),
        Some(case.id),
        json!({}),
        instant("2026-09-01T15:00:00Z"),
    )
    .await?;
    sweep_at("2026-09-02T18:00:00Z").await?;
    assert_eq!(alerts_for(&case).await?.len(), 1);
    sweep_at("2026-10-31T18:00:00Z").await?;
    let alerts = alerts_for(&case).await?;
    assert_eq!(alerts.len(), 2);
    assert_eq!(alerts[0].status, "dismissed", "history is kept");
    assert_eq!(alerts[1].status, "open");
    assert_eq!(alerts[1].last_movement_on, date("2026-09-01"));
    Ok(())
}

#[laravel::test]
async fn a_snoozed_alert_comes_back_when_the_snooze_ends(app: Application) -> laravel::Result<()> {
    let firm = demo_firm(&app).await?;
    let case = case_moved_on(&firm, None, "2026-05-01").await?;
    sweep_at(NOW).await?;
    let mut alert = alerts_for(&case).await?.remove(0);
    update!(alert {
        status: "dismissed",
        dismissed_reason: Some("Rever em agosto".to_string()),
        dismissed_until: Some(date("2026-08-01")),
    })
    .await?;

    sweep_at("2026-07-31T18:00:00Z").await?;
    assert_eq!(alerts_for(&case).await?.len(), 1, "snoozed until 01/08");

    sweep_at("2026-08-01T18:00:00Z").await?;
    let alerts = alerts_for(&case).await?;
    assert_eq!(alerts.len(), 2);
    assert_eq!(alerts[1].status, "open");
    assert_eq!(alerts[1].days_without_movement, 92);
    Ok(())
}
