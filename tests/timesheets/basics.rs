use app::services::timesheets;
use laravel::db::query;
use laravel::testing::prelude::*;

use super::{DAY, create_http_entry, setup};

#[test]
fn duration_parser_and_half_up_amounts_are_exact() {
    assert_eq!(timesheets::parse_duration("1h30"), Some(90));
    assert_eq!(timesheets::parse_duration("1:30"), Some(90));
    assert_eq!(timesheets::parse_duration("90"), Some(90));
    assert_eq!(timesheets::parse_duration("24:00"), Some(1440));
    assert_eq!(timesheets::parse_duration("1:3"), None);
    assert_eq!(timesheets::parse_duration("1h3"), None);
    assert_eq!(timesheets::parse_duration("1.5"), None);
    assert_eq!(timesheets::parse_duration("1441"), None);
    assert_eq!(timesheets::parse_duration("1:60"), None);
    assert_eq!(timesheets::parse_duration("1h99"), None);
    assert_eq!(timesheets::parse_duration("+1h"), None);
    assert_eq!(timesheets::parse_duration("-30"), None);
    assert_eq!(timesheets::amount_cents(35_000, 50), Some(29_167));
    assert_eq!(timesheets::amount_cents(35_000, 1), Some(583));
}

#[test]
fn csv_formula_prefixes_are_escaped() {
    for prefix in ['=', '+', '-', '@', '\t', '\r'] {
        let cell = timesheets::csv_cell(&format!("{prefix}formula"));
        assert!(cell.starts_with("\"'"));
    }
    assert_eq!(timesheets::csv_cell("safe"), "\"safe\"");
    assert_eq!(timesheets::csv_cell("say \"hi\""), "\"say \"\"hi\"\"\"");
}

#[laravel::test]
async fn duration_validation_and_daily_1440_minute_limit_are_enforced(app: Application) -> laravel::Result<()> {
    let f = setup().await?;
    create_http_entry(&app, &f.supervised, f.legal_case.id, DAY, "30")
        .await
        .assert_redirect();
    create_http_entry(&app, &f.collaborator, f.legal_case.id, DAY, "800")
        .await
        .assert_redirect_to("/erp/horas");
    create_http_entry(&app, &f.collaborator, f.legal_case.id, DAY, "640")
        .await
        .assert_redirect_to("/erp/horas");
    create_http_entry(&app, &f.collaborator, f.legal_case.id, DAY, "1")
        .await
        .assert_status(422);
    create_http_entry(&app, &f.collaborator, f.legal_case.id, "2026-12-03", "1h3")
        .await
        .assert_status(422);
    for invalid in ["1:60", "1h99", "+1h", "-30"] {
        create_http_entry(&app, &f.collaborator, f.legal_case.id, "2026-12-03", invalid)
            .await
            .assert_status(422);
    }
    let total: i64 = query!("SELECT SUM(minutes) FROM time_entries WHERE firm_id = {f.firm.id} AND membership_id = (SELECT id FROM firm_user WHERE firm_id = {f.firm.id} AND user_id = {f.collaborator.id}) AND worked_on = {DAY}::date")
        .scalar().await?.unwrap_or_default();
    assert_eq!(total, 1440);
    Ok(())
}

#[laravel::test]
async fn concurrent_daily_inserts_cannot_exceed_1440_minutes(app: Application) -> laravel::Result<()> {
    let f = setup().await?;
    let member = &f.collaborator;
    let case_id = f.legal_case.id;
    let (first, second) = tokio::join!(
        Box::pin(async { create_http_entry(&app, member, case_id, DAY, "800").await }),
        Box::pin(async { create_http_entry(&app, member, case_id, DAY, "800").await }),
    );
    let statuses = [first.status(), second.status()];
    assert_eq!(
        statuses.iter().filter(|status| **status == 302).count(),
        1,
        "{statuses:?}"
    );
    assert_eq!(
        statuses.iter().filter(|status| **status == 422).count(),
        1,
        "{statuses:?}"
    );
    let total: i64 = query!("SELECT COALESCE(SUM(minutes), 0) FROM time_entries WHERE firm_id = {f.firm.id} AND membership_id = (SELECT id FROM firm_user WHERE firm_id = {f.firm.id} AND user_id = {member.id}) AND worked_on = {DAY}::date")
        .scalar().await?.unwrap_or_default();
    assert_eq!(total, 800);
    Ok(())
}
