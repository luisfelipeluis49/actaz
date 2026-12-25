//! Scheduled management report delivery by e-mail (#222).

use app::jobs::{DeliverMailOutbox, SendScheduledReports};
use app::mail::OutboxPlainMail;
use app::models::{
    EXPORT_DATA_PERMISSION, Firm, FirmUser, LegalCase, MailOutbox, ScheduledReport, ScheduledReportRun, Task, User,
};
use app::services::member_removal;
use laravel::db;
use laravel::mail;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::{ToSpan, civil};
use serde_json::json;

use crate::common::members::{ADMIN_EMAIL, LAWYER_EMAIL, add_member, seeded_firm, seeded_profile, seeded_user};

const BASE: &str = "/erp/relatorios/agendamentos";

async fn grant(email: &str, permission: &str) -> laravel::Result<()> {
    db::query!(
        "INSERT INTO profile_permission (profile_id, permission_id)
         SELECT fu.profile_id, p.id FROM firm_user fu
         JOIN users u ON u.id = fu.user_id, permissions p
         WHERE u.email = {email} AND p.key = {permission}
         ON CONFLICT DO NOTHING"
    )
    .insert()
    .await?;
    Ok(())
}

async fn revoke(email: &str, permission: &str) -> laravel::Result<()> {
    db::query!(
        "DELETE FROM profile_permission
         WHERE profile_id IN (SELECT fu.profile_id FROM firm_user fu JOIN users u ON u.id = fu.user_id WHERE u.email = {email})
           AND permission_id IN (SELECT id FROM permissions WHERE key = {permission})"
    )
    .delete()
    .await?;
    Ok(())
}

async fn make_due(schedule_id: i64) -> laravel::Result<()> {
    let past = laravel::now().timestamp() - 10.minutes();
    db::query!("UPDATE scheduled_reports SET next_run_at = {past} WHERE id = {schedule_id}")
        .update()
        .await?;
    Ok(())
}

async fn open_case(firm_id: i64, responsible_id: i64, sealed: bool, title: &str) -> laravel::Result<()> {
    create!(LegalCase::factory() {
        firm_id: firm_id,
        title: title,
        responsible_user_id: Some(responsible_id),
        is_sealed: sealed,
        opened_on: Some(civil::date(2026, 1, 10)),
    })
    .await?;
    Ok(())
}

async fn create_schedule_via_http(
    app: &Application,
    actor: &User,
    name: &str,
    tab: &str,
    recipients: &[i64],
    responsible_user_id: Option<i64>,
) -> laravel::Result<i64> {
    app.post(BASE)
        .acting_as(actor)
        .json(json!({
            "name": name,
            "report_tab": tab,
            "frequency": "daily",
            "period_months": 12,
            "responsible_user_id": responsible_user_id,
            "recipient_user_ids": recipients,
        }))
        .await
        .assert_redirect();

    Ok(ScheduledReport::query()
        .order_by(ScheduledReport::id.desc())
        .first_or_fail()
        .await?
        .id)
}

async fn outbox_for_user(firm_id: i64, user_id: i64) -> laravel::Result<Vec<MailOutbox>> {
    MailOutbox::query()
        .filter(MailOutbox::firm_id.eq(firm_id) & MailOutbox::recipient_user_id.eq(user_id))
        .order_by(MailOutbox::id.asc())
        .get()
        .await
}

/// Two-role test: Admin sees visible + sealed case (2); AutonomousLawyer sees ONLY visible case (1).
#[laravel::test(app = app::testing::create)]
async fn two_role_delivery_filters_sealed_cases_per_recipient(app: Application) -> laravel::Result<()> {
    let fake_mail = mail::fake();
    let firm = seeded_firm().await?;
    let admin = seeded_user(ADMIN_EMAIL).await?;
    let lawyer = seeded_user(LAWYER_EMAIL).await?;
    grant(LAWYER_EMAIL, "relatorios.ver").await?;
    grant(LAWYER_EMAIL, EXPORT_DATA_PERMISSION).await?;

    open_case(firm.id, admin.id, false, "Processo Público").await?;
    open_case(firm.id, admin.id, true, "Processo Sigiloso Restrito").await?;

    let schedule_id =
        create_schedule_via_http(&app, &admin, "KPIs Diários", "kpis", &[admin.id, lawyer.id], None).await?;
    make_due(schedule_id).await?;
    SendScheduledReports.handle().await?;
    DeliverMailOutbox::default().handle().await?;
    assert_eq!(fake_mail.sent::<OutboxPlainMail>().len(), 2);

    let admin_body = outbox_for_user(firm.id, admin.id).await?[0]
        .body_encrypted
        .as_str()
        .to_owned();
    let lawyer_body = outbox_for_user(firm.id, lawyer.id).await?[0]
        .body_encrypted
        .as_str()
        .to_owned();
    assert!(admin_body.contains("Processos abertos: 2"));
    assert!(lawyer_body.contains("Processos abertos: 1"));
    assert!(!lawyer_body.contains("Processos abertos: 2"));
    assert!(!lawyer_body.contains("Processo Sigiloso Restrito"));

    let exports: i64 = db::query!(
        "SELECT COUNT(*) FROM export_logs WHERE firm_id = {firm.id} AND export_kind = 'scheduled_report_kpis'"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or(0);
    assert_eq!(exports, 2);
    Ok(())
}

/// Revoking `finance.view` before send time skips that recipient without failing the run or leaking data.
#[laravel::test(app = app::testing::create)]
async fn revoked_tab_permission_at_send_time_skips_recipient(app: Application) -> laravel::Result<()> {
    let fake_mail = mail::fake();
    let firm = seeded_firm().await?;
    let admin = seeded_user(ADMIN_EMAIL).await?;
    let lawyer = seeded_user(LAWYER_EMAIL).await?;
    grant(LAWYER_EMAIL, "relatorios.ver").await?;
    grant(LAWYER_EMAIL, EXPORT_DATA_PERMISSION).await?;
    grant(LAWYER_EMAIL, "finance.view").await?;

    let schedule_id = create_schedule_via_http(
        &app,
        &admin,
        "Financeiro Diário",
        "financeiro",
        &[admin.id, lawyer.id],
        None,
    )
    .await?;
    revoke(LAWYER_EMAIL, "finance.view").await?;
    make_due(schedule_id).await?;

    SendScheduledReports.handle().await?;
    DeliverMailOutbox::default().handle().await?;
    assert_eq!(fake_mail.sent::<OutboxPlainMail>().len(), 1);
    assert_eq!(outbox_for_user(firm.id, admin.id).await?.len(), 1);
    assert!(outbox_for_user(firm.id, lawyer.id).await?.is_empty());

    let run = ScheduledReportRun::query()
        .filter(ScheduledReportRun::scheduled_report_id.eq(schedule_id))
        .first_or_fail()
        .await?;
    assert_eq!(run.status, "partial");
    assert_eq!(run.recipients_enqueued, 1);
    assert_eq!(run.recipients_skipped, 1);
    Ok(())
}

/// CSV formula-injection payload (`=CMD|...`) is neutralised with a leading apostrophe in the e-mailed CSV.
#[laravel::test(app = app::testing::create)]
async fn emailed_csv_neutralises_formula_injection(app: Application) -> laravel::Result<()> {
    let fake_mail = mail::fake();
    let firm = seeded_firm().await?;
    let admin = seeded_user(ADMIN_EMAIL).await?;
    db::query!("UPDATE users SET name = '=CMD|'' /C calc''!A0' WHERE id = {admin.id}")
        .update()
        .await?;
    create!(Task::factory() {
        firm_id: firm.id,
        area: "law",
        assignee_id: Some(admin.id),
        status: "todo",
    })
    .await?;

    let schedule_id = create_schedule_via_http(&app, &admin, "Tarefas", "tarefas", &[admin.id], None).await?;
    make_due(schedule_id).await?;

    SendScheduledReports.handle().await?;
    DeliverMailOutbox::default().handle().await?;
    assert_eq!(fake_mail.sent::<OutboxPlainMail>().len(), 1);

    let rows = outbox_for_user(firm.id, admin.id).await?;
    let body = rows[0].body_encrypted.as_str();
    assert!(body.contains("\"'=CMD|"), "formula must be neutralised: {body}");
    assert!(
        !body.lines().any(|line| line.starts_with('=')),
        "no raw formula: {body}"
    );
    Ok(())
}

/// Pause, resume, self-unsubscribe/resubscribe, idempotent same-day re-run, Inertia props, and delete.
#[laravel::test(app = app::testing::create)]
async fn lifecycle_pause_unsubscribe_idempotency_and_delete(app: Application) -> laravel::Result<()> {
    let _fake_mail = mail::fake();
    let firm = seeded_firm().await?;
    let admin = seeded_user(ADMIN_EMAIL).await?;
    let lawyer = seeded_user(LAWYER_EMAIL).await?;
    grant(LAWYER_EMAIL, "relatorios.ver").await?;

    let id = create_schedule_via_http(&app, &admin, "Resumo Semanal", "kpis", &[admin.id, lawyer.id], None).await?;
    assert_inertia_lists_schedule(&app, &admin, "Resumo Semanal").await;

    post_action(&app, &admin, id, "pausar").await;
    make_due(id).await?;
    SendScheduledReports.handle().await?;
    assert!(outbox_for_user(firm.id, admin.id).await?.is_empty());

    post_action(&app, &admin, id, "retomar").await;
    post_action(&app, &admin, id, "cancelar-inscricao").await;
    make_due(id).await?;
    SendScheduledReports.handle().await?;
    assert!(outbox_for_user(firm.id, admin.id).await?.is_empty());

    post_action(&app, &admin, id, "reinscrever").await;
    make_due(id).await?;
    SendScheduledReports.handle().await?;
    assert_eq!(count_runs(id).await?, 1);

    app.delete(format!("{BASE}/{id}"))
        .acting_as(&admin)
        .await
        .assert_redirect();
    assert!(ScheduledReport::find(id).await?.is_none());
    assert!(count_schedule_audits(firm.id).await? >= 5);
    Ok(())
}

async fn post_action(app: &Application, actor: &User, id: i64, action: &str) {
    app.post(format!("{BASE}/{id}/{action}"))
        .acting_as(actor)
        .await
        .assert_redirect();
}

async fn assert_inertia_lists_schedule(app: &Application, actor: &User, name: &str) {
    app.get("/erp/relatorios")
        .acting_as(actor)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("can_manage_schedules", true)
        .equals("scheduled_reports.0.name", name);
}

async fn count_runs(schedule_id: i64) -> laravel::Result<i64> {
    Ok(
        db::query!("SELECT COUNT(*) FROM scheduled_report_runs WHERE scheduled_report_id = {schedule_id}")
            .scalar::<i64>()
            .await?
            .unwrap_or(0),
    )
}

async fn count_schedule_audits(firm_id: i64) -> laravel::Result<i64> {
    Ok(
        db::query!("SELECT COUNT(*) FROM activity_log WHERE firm_id = {firm_id} AND action LIKE 'reports.schedule.%'")
            .scalar::<i64>()
            .await?
            .unwrap_or(0),
    )
}

/// Cross-firm access returns uniform 404; non-member / other-firm recipients are rejected.
#[laravel::test(app = app::testing::create)]
async fn cross_firm_isolation_and_non_member_recipient_rejection(app: Application) -> laravel::Result<()> {
    let firm_a = seeded_firm().await?;
    let admin_a = seeded_user(ADMIN_EMAIL).await?;
    let firm_b = create!(Firm::factory() {}).await?;
    let admin_b = User::factory().create().await?;
    add_member(&firm_b, &admin_b, seeded_profile("Administrator").await?.id).await?;

    let rejected = json!({
        "name": "Invasão",
        "report_tab": "kpis",
        "frequency": "daily",
        "period_months": 12,
        "recipient_user_ids": [admin_b.id],
    });
    app.post(BASE)
        .acting_as(&admin_a)
        .json(&rejected)
        .await
        .assert_status(422);
    assert!(
        ScheduledReport::query()
            .filter(ScheduledReport::firm_id.eq(firm_a.id))
            .get()
            .await?
            .is_empty()
    );

    let id = create_schedule_via_http(&app, &admin_a, "Interno A", "kpis", &[admin_a.id], None).await?;
    for path in ["pausar", "retomar", "cancelar-inscricao"] {
        app.post(format!("{BASE}/{id}/{path}"))
            .acting_as(&admin_b)
            .await
            .assert_status(404);
    }
    app.delete(format!("{BASE}/{id}"))
        .acting_as(&admin_b)
        .await
        .assert_status(404);
    Ok(())
}

/// Removing a member deletes their schedule recipient rows and pauses empty schedules.
#[laravel::test(app = app::testing::create)]
async fn member_removal_cleans_recipients_and_pauses_empty_schedule(app: Application) -> laravel::Result<()> {
    let firm = seeded_firm().await?;
    let admin = seeded_user(ADMIN_EMAIL).await?;
    let leaving = User::factory().create().await?;
    add_member(&firm, &leaving, seeded_profile("AutonomousLawyer").await?.id).await?;
    let membership = FirmUser::active_in_firm(leaving.id, firm.id)
        .await?
        .expect("active membership");

    let id = create_schedule_via_http(&app, &admin, "Só do Saindo", "kpis", &[leaving.id], Some(leaving.id)).await?;
    member_removal::remove(membership.user_id, &membership, &Default::default()).await?;

    let remaining: i64 = db::query!(
        "SELECT COUNT(*) FROM scheduled_report_recipients WHERE firm_id = {firm.id} AND user_id = {leaving.id}"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or(0);
    assert_eq!(remaining, 0);

    let schedule = ScheduledReport::find_or_fail(id).await?;
    assert!(schedule.paused_at.is_some(), "empty schedule must be paused");
    assert!(FirmUser::active_in_firm(leaving.id, firm.id).await?.is_none());
    Ok(())
}

/// A report about the work of one person, sent to a colleague. Without the filter it would show the whole firm (#519).
#[laravel::test(app = app::testing::create)]
async fn a_report_about_a_removed_member_stops_and_never_widens(app: Application) -> laravel::Result<()> {
    let firm = seeded_firm().await?;
    let admin = seeded_user(ADMIN_EMAIL).await?;
    let leaving = User::factory().create().await?;
    add_member(&firm, &leaving, seeded_profile("AutonomousLawyer").await?.id).await?;
    let membership = FirmUser::active_in_firm(leaving.id, firm.id)
        .await?
        .expect("active membership");
    let about = create_schedule_via_http(&app, &admin, "Só dela", "kpis", &[admin.id], Some(leaving.id)).await?;
    let all = create_schedule_via_http(&app, &admin, "Do escritório", "kpis", &[admin.id], None).await?;

    member_removal::remove(admin.id, &membership, &Default::default()).await?;

    let about = ScheduledReport::find_or_fail(about).await?;
    assert!(about.paused_at.is_some());
    assert_eq!(
        about.responsible_user_id,
        Some(leaving.id),
        "resumed by hand, it stays about them"
    );
    assert!(ScheduledReport::find_or_fail(all).await?.paused_at.is_none());
    Ok(())
}
