//! The numbers of the indicators: windows, sums and what is left out.

use app::models::{PublicationReview, StagnationAlert};
use app::services::{finance, timesheets};
use laravel::db::query;
use laravel::model::update;

use super::*;
use crate::common::finance::category;
use crate::common::members::member;

#[laravel::test]
async fn fatal_deadlines_cover_seven_days_and_count_overdue_apart(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let case = case(&office.firm, "Ação de cobrança", None).await?;
    for fatal in [
        "2027-02-01",
        "2027-03-09",
        "2027-03-10",
        "2027-03-10",
        "2027-03-16",
        "2027-03-17",
    ] {
        deadline(&case, "Prazo", fatal).await?;
    }

    let fatal = prop(&app, &office.lawyer, "kpis.fatal_deadlines").await;

    assert_eq!(
        fatal,
        json!({
            "count": 3,
            "overdue": 2,
            "next_date": "2027-03-10",
            "days": [
                { "date": "2027-03-10", "count": 2 },
                { "date": "2027-03-11", "count": 0 },
                { "date": "2027-03-12", "count": 0 },
                { "date": "2027-03-13", "count": 0 },
                { "date": "2027-03-14", "count": 0 },
                { "date": "2027-03-15", "count": 0 },
                { "date": "2027-03-16", "count": 1 },
            ],
        })
    );
    Ok(())
}

#[laravel::test]
async fn the_next_fatal_date_may_lie_beyond_the_seven_days(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let case = case(&office.firm, "Ação de cobrança", None).await?;
    deadline(&case, "Vencido", "2027-03-01").await?;
    deadline(&case, "Distante", "2027-04-20").await?;

    home(&app, &office.lawyer)
        .await
        .equals("kpis.fatal_deadlines.count", 0)
        .equals("kpis.fatal_deadlines.overdue", 1)
        .equals("kpis.fatal_deadlines.next_date", "2027-04-20");
    Ok(())
}

async fn log_time(case: &LegalCase, user: &User, worked_on: &str, minutes: i32) -> laravel::Result<()> {
    let (firm_id, membership_id) = (case.firm_id, member(case.firm_id, user.id).await?);
    let (worked_on, description) = (
        date(worked_on),
        timesheets::encrypt_description("Análise de documentos")?,
    );
    query!(
        "INSERT INTO time_entries (firm_id, membership_id, legal_case_id, worked_on, minutes, description)
         VALUES ({firm_id}, {membership_id}, {case.id}, {worked_on}, {minutes}, {description})"
    )
    .insert()
    .await?;
    Ok(())
}

#[laravel::test]
async fn hours_are_the_users_own_from_monday_to_sunday(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let open = case(&office.firm, "Ação de cobrança", None).await?;
    let sealed = sealed_case(&office.firm, &office.admin, "Divórcio litigioso", None).await?;
    for (worked_on, minutes) in [
        ("2027-03-07", 600), // Sunday of last week
        ("2027-03-08", 90),
        ("2027-03-10", 30),
        ("2027-03-10", 45),
        ("2027-03-14", 60),
        ("2027-03-15", 600), // Monday of next week
    ] {
        log_time(&open, &office.lawyer, worked_on, minutes).await?;
    }
    log_time(&sealed, &office.lawyer, "2027-03-09", 500).await?;
    log_time(&open, &office.admin, "2027-03-09", 500).await?;

    let hours = prop(&app, &office.lawyer, "kpis.hours_week").await;

    assert_eq!(hours["minutes"], 225);
    assert_eq!(each(&hours["days"], "minutes"), [90, 0, 75, 0, 0, 0, 60]);
    assert_eq!(hours["days"][0]["date"], "2027-03-08");
    assert_eq!(hours["days"][6]["date"], "2027-03-14");
    Ok(())
}

async fn title(office: &Office, kind: &str, due_on: &str, amount_cents: i64) -> laravel::Result<i64> {
    let code = if kind == "receber" {
        "honorarios_contratuais"
    } else {
        "aluguel"
    };
    let new = finance::NewTitle {
        kind,
        category_id: category(office.firm.id, code).await?,
        default_account_id: None,
        contact_id: None,
        legal_case_id: None,
        description: "Título de teste",
        document_number: None,
        issued_on: "2027-01-01",
        due_on,
        competence_month: "2027-01-01",
        amount_cents,
        installments: 1,
        created_by: member(office.firm.id, office.admin.id).await?,
        audit_user_id: office.admin.id,
    };
    Ok(finance::create_titles(office.firm.id, new).await?[0])
}

async fn settle(office: &Office, title_id: i64, account_id: i64, principal_cents: i64) -> laravel::Result<i64> {
    let settlement = finance::NewSettlement {
        account_id,
        principal_cents,
        acrescimo_cents: 0,
        desconto_cents: 0,
        paid_on: "2027-02-02",
        created_by: member(office.firm.id, office.admin.id).await?,
        audit_user_id: office.admin.id,
    };
    finance::settle_title(office.firm.id, title_id, settlement).await
}

async fn bank_account(office: &Office) -> laravel::Result<i64> {
    let account = finance::NewAccount {
        kind: "banco",
        name: "Conta corrente",
        bank_code: None,
        branch: None,
        account_number: None,
        opening_balance_cents: 0,
        opened_on: "2027-01-01",
        audit_user_id: office.admin.id,
    };
    finance::create_account(office.firm.id, account).await
}

async fn undo_settlement(office: &Office, entry_id: i64) -> laravel::Result<()> {
    let (firm_id, membership_id) = (office.firm.id, member(office.firm.id, office.admin.id).await?);
    let settlement_id = query!("SELECT id FROM finance_title_settlements WHERE entry_id = {entry_id}")
        .scalar::<i64>()
        .await?
        .expect("the settlement");
    finance::undo_title_settlement(firm_id, settlement_id, membership_id, office.admin.id, "2027-02-03").await?;
    Ok(())
}

#[laravel::test]
async fn receivables_are_what_is_still_owed_in_the_next_thirty_days(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    title(&office, "receber", "2027-03-10", 1_000).await?;
    title(&office, "receber", "2027-04-08", 20_000).await?; // the thirtieth day
    title(&office, "receber", "2027-04-09", 300_000).await?;
    title(&office, "receber", "2027-03-09", 4_000_000).await?;
    title(&office, "pagar", "2027-03-12", 50_000_000).await?;
    let cancelled = title(&office, "receber", "2027-03-12", 600_000_000).await?;
    finance::cancel_title(office.firm.id, cancelled, "Contrato encerrado", office.admin.id).await?;

    let receivables = prop(&app, &office.admin, "kpis.receivables_30d").await;

    assert_eq!(
        receivables,
        json!({ "amount_cents": 21_000, "overdue_cents": 4_000_000, "count": 2 })
    );

    let (_, other_admin) = other_office().await?;
    let theirs = prop(&app, &other_admin, "kpis.receivables_30d").await;
    assert_eq!(theirs, json!({ "amount_cents": 0, "overdue_cents": 0, "count": 0 }));
    Ok(())
}

#[laravel::test]
async fn receivables_are_net_of_settlements_that_still_stand(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let account = bank_account(&office).await?;
    let partly_paid = title(&office, "receber", "2027-03-15", 10_000).await?;
    settle(&office, partly_paid, account, 1_500).await?;
    settle(&office, partly_paid, account, 2_500).await?;
    let undone = settle(&office, partly_paid, account, 4_000).await?;
    undo_settlement(&office, undone).await?;
    let paid = title(&office, "receber", "2027-03-15", 7_000).await?;
    settle(&office, paid, account, 7_000).await?;

    let receivables = prop(&app, &office.admin, "kpis.receivables_30d").await;

    assert_eq!(
        receivables,
        json!({ "amount_cents": 6_000, "overdue_cents": 0, "count": 1 })
    );
    Ok(())
}

/// A pending review of a deadline assigned to `assignee`.
async fn pending_review(case: &LegalCase, firm: &Firm, assignee: &User) -> laravel::Result<()> {
    let mut flagged = deadline(case, "Contestação", "2027-03-20").await?;
    update!(flagged {
        assignee_id: Some(assignee.id)
    })
    .await?;
    let source = publication(firm, "2027-03-01").await?;
    create!(PublicationReview {
        firm_id: firm.id,
        publication_id: source.id,
        deadline_id: flagged.id,
        kind: "cancelled",
        previous_sha256: "0".repeat(64),
        current_sha256: "1".repeat(64),
        fatal_deadline_before: flagged.fatal_deadline,
    })
    .await?;
    Ok(())
}

async fn stalled(case: &LegalCase, responsible: &User) -> laravel::Result<()> {
    create!(StagnationAlert::factory() {
        firm_id: case.firm_id,
        legal_case_id: case.id,
        responsible_user_id: Some(responsible.id),
    })
    .await?;
    Ok(())
}

#[laravel::test]
async fn reviews_and_stalled_cases_repeat_the_two_widgets(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let mine = case(&office.firm, "Ação de cobrança", None).await?;
    let theirs = case(&office.firm, "Ação revisional", None).await?;
    pending_review(&mine, &office.firm, &office.lawyer).await?;
    pending_review(&theirs, &office.firm, &office.admin).await?;
    stalled(&mine, &office.lawyer).await?;
    stalled(&theirs, &office.admin).await?;

    home(&app, &office.lawyer)
        .await
        .equals("kpis.reviews_pending", json!({ "count": 1 }))
        .equals("publication_ops.my_pending_reviews", 1)
        .equals("kpis.stalled_cases", json!({ "count": 1 }))
        .equals("stagnation_alerts.open_count", 1);
    Ok(())
}
