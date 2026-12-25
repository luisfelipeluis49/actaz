//! Management reports (#73, ADR 0069): permissions, the Financeiro tab's extra permission, sealed and confidential
//! cases left out of every count, cross-firm isolation, task aggregation, and CSV guards (neutralised formulas and
//! export permission). Seeded firm has no cases or tasks, so every count below starts from zero.

use app::models::{Firm, LegalCase, Task, User};
use laravel::db::query;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::civil;

const PATH: &str = "/erp/relatorios";

fn day(text: &str) -> civil::Date {
    text.parse().expect("valid civil date")
}

async fn seed() -> laravel::Result<i64> {
    Ok(Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?
        .id)
}

async fn user(login: &str) -> laravel::Result<User> {
    User::query()
        .filter(User::email.eq(format!("{login}@gammarogoncalves.com.br")))
        .first_or_fail()
        .await
}

/// Gives every member of the seeded user's profile one extra permission (test setup only).
async fn grant(login: &str, permission: &str) -> laravel::Result<()> {
    let email = format!("{login}@gammarogoncalves.com.br");
    query!(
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

/// Autonomous lawyer, granted the report permission but not the finance read permission.
async fn reports_only_lawyer() -> laravel::Result<User> {
    seed().await?;
    grant("autonomo", "relatorios.ver").await?;
    user("autonomo").await
}

async fn open_case(firm_id: i64, responsible: i64, sealed: bool, title: &str) -> laravel::Result<i64> {
    Ok(create!(LegalCase::factory() {
        firm_id: firm_id,
        title: title,
        responsible_user_id: Some(responsible),
        is_sealed: sealed,
        opened_on: Some(day("2026-01-01")),
    })
    .await?
    .id)
}

/// The page, its tabs and the permission checks: no `relatorios.ver` means 403 whatever the query string holds.
#[laravel::test]
async fn reports_need_relatorios_ver(app: Application) -> laravel::Result<()> {
    seed().await?;
    app.get(PATH).await.assert_redirect();
    let admin = user("admin").await?;
    app.get(PATH)
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Erp/Relatorios/Index");
    for login in ["autonomo", "supervisionado", "colaborador"] {
        let member = user(login).await?;
        app.get(PATH).acting_as(&member).await.assert_forbidden();
        app.get(format!("{PATH}?aba=financeiro"))
            .acting_as(&member)
            .await
            .assert_forbidden();
    }
    Ok(())
}

/// Financeiro needs `finance.view` on top of `relatorios.ver`; the other tabs do not.
#[laravel::test]
async fn financeiro_tab_needs_finance_view(app: Application) -> laravel::Result<()> {
    let lawyer = reports_only_lawyer().await?;
    app.get(PATH).acting_as(&lawyer).await.assert_ok();
    app.get(format!("{PATH}?aba=tarefas"))
        .acting_as(&lawyer)
        .await
        .assert_ok();
    app.get(format!("{PATH}?aba=financeiro"))
        .acting_as(&lawyer)
        .await
        .assert_forbidden();
    app.get(format!("{PATH}/financeiro/csv"))
        .acting_as(&lawyer)
        .await
        .assert_forbidden();
    Ok(())
}

/// Unknown tabs answer 404, never an empty page.
#[laravel::test]
async fn unknown_tab_is_not_found(app: Application) -> laravel::Result<()> {
    seed().await?;
    let admin = user("admin").await?;
    app.get(format!("{PATH}?aba=taxa-de-exito"))
        .acting_as(&admin)
        .await
        .assert_status(404);
    Ok(())
}

/// A sealed case the viewer cannot see changes no total; the admin, who sees everything, counts it. Another firm's
/// cases never count.
#[laravel::test]
async fn hidden_sealed_and_other_firm_cases_do_not_change_counts(app: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
    let lawyer = reports_only_lawyer().await?;
    let admin = user("admin").await?;
    let admin_member = admin.id;
    open_case(firm_id, admin_member, false, "Processo visível").await?;
    app.get(format!("{PATH}?aba=kpis"))
        .acting_as(&lawyer)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("report.metrics.0.value", 1);

    open_case(firm_id, admin_member, true, "Processo sigiloso").await?;
    let other = create!(Firm::factory() {}).await?.id;
    open_case(other, admin_member, false, "Outra firma").await?;

    app.get(format!("{PATH}?aba=kpis"))
        .acting_as(&lawyer)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("report.metrics.0.value", 1);
    app.get(format!("{PATH}?aba=kpis"))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("report.metrics.0.value", 2);
    Ok(())
}

/// Task counts split open, overdue and completed in the period, per assignee; names come from the member list.
#[laravel::test]
async fn task_counts_follow_status_and_due_date(app: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
    let admin = user("admin").await?;
    create!(Task::factory() {
        firm_id: firm_id,
        area: "law",
        assignee_id: Some(admin.id),
        status: "todo",
        due_on: Some(day("2000-01-01")),
    })
    .await?;
    create!(Task::factory() {
        firm_id: firm_id,
        area: "law",
        assignee_id: Some(admin.id),
        status: "todo",
        due_on: None,
    })
    .await?;
    create!(Task::factory() {
        firm_id: firm_id,
        area: "law",
        assignee_id: Some(admin.id),
        status: "done",
        completed_at: Some(laravel::now().timestamp()),
    })
    .await?;

    app.get(format!("{PATH}?aba=tarefas"))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("report.metrics.0.value", 2)
        .equals("report.metrics.1.value", 1)
        .equals("report.metrics.2.value", 1);
    Ok(())
}

/// CSV needs `export.data`; the neutralised member name starts with an apostrophe, never a formula.
#[laravel::test]
async fn csv_export_is_guarded_and_neutralises_formulas(app: Application) -> laravel::Result<()> {
    let firm_id = seed().await?;
    let lawyer = reports_only_lawyer().await?;
    let admin = user("admin").await?;
    query!("UPDATE users SET name = '=HYPERLINK(\"http://example.invalid\")' WHERE id = {admin.id}")
        .update()
        .await?;
    create!(Task::factory() {
        firm_id: firm_id,
        area: "law",
        assignee_id: Some(admin.id),
        status: "todo",
    })
    .await?;

    app.get(format!("{PATH}/tarefas/csv"))
        .acting_as(&lawyer)
        .await
        .assert_forbidden();

    let body = app
        .get(format!("{PATH}/tarefas/csv"))
        .acting_as(&admin)
        .await
        .assert_download("relatorio-tarefas.csv")
        .text();
    assert!(body.starts_with("\"Responsável\""), "header row first: {body}");
    assert!(body.contains("\"'=HYPERLINK"), "formula neutralised: {body}");
    assert!(
        !body.lines().any(|line| line.starts_with('=')),
        "no raw formula cell: {body}"
    );
    Ok(())
}

/// Every tab and its CSV answer on an empty firm, so each SQL aggregate runs against the real schema.
#[laravel::test]
async fn every_tab_and_csv_answers(app: Application) -> laravel::Result<()> {
    seed().await?;
    let admin = user("admin").await?;
    for tab in ["kpis", "tarefas", "financeiro", "conversao", "perdas", "exito"] {
        app.get(format!("{PATH}?aba={tab}&de=2026-01&ate=2026-12"))
            .acting_as(&admin)
            .await
            .assert_ok()
            .assert_inertia()
            .component("Erp/Relatorios/Index");
        app.get(format!("{PATH}/{tab}/csv?de=2026-01&ate=2026-12"))
            .acting_as(&admin)
            .await
            .assert_download(&format!("relatorio-{tab}.csv"));
    }
    app.get(format!("{PATH}?aba=kpis&de=2026-12&ate=2026-01"))
        .acting_as(&admin)
        .await
        .assert_redirect();
    Ok(())
}

#[test]
fn the_csv_writes_money_in_reais_and_says_so_in_the_header() {
    use app::services::reports::{Column, TabReport, to_csv};
    let report = TabReport {
        metrics: Vec::new(),
        columns: vec![
            Column {
                label: "Valor em aberto",
                format: "brl",
            },
            Column {
                label: "Títulos",
                format: "int",
            },
        ],
        rows: vec![vec![serde_json::json!(-123_405), serde_json::json!(2)]],
    };
    assert_eq!(
        to_csv(&report),
        "\"Valor em aberto (R$)\",\"Títulos\"\r\n\"-1234,05\",2\r\n"
    );
}
