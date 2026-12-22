//! `listar_processos_parados`: the open stagnation alerts, as the daily job stored them.

use super::{Desk, SEALED_TEXTS, assert_not_disclosed, listed_and_restricted, sealed_case, setup_firm_and_admin};
use crate::common::members::member_with_permissions;
use crate::common::parse::date;
use app::models::{Firm, LegalCase, StagnationAlert};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::json;

const TOOL: &str = "listar_processos_parados";

async fn alert(case: &LegalCase, days: i32) -> laravel::Result<StagnationAlert> {
    create!(StagnationAlert::factory() {
        firm_id: case.firm_id,
        legal_case_id: case.id,
        responsible_user_id: case.responsible_user_id,
        last_movement_on: date("2026-01-05"),
        days_without_movement: days,
        threshold_days: 60,
    })
    .await
}

async fn case(firm_id: i64, title: &str) -> laravel::Result<LegalCase> {
    create!(LegalCase::factory() { firm_id: firm_id, title: title.to_string() }).await
}

#[laravel::test]
async fn lists_open_alerts_longest_first(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let mut longest = case(firm.id, "Usucapião").await?;
    update!(longest {
        responsible_user_id: Some(admin.id)
    })
    .await?;
    let shorter = case(firm.id, "Inventário").await?;
    alert(&shorter, 61).await?;
    alert(&longest, 180).await?;
    let mut dismissed = alert(&case(firm.id, "Dispensado").await?, 300).await?;
    update!(dismissed {
        status: "dismissed".to_string()
    })
    .await?;
    let desk = Desk::open(&firm, &admin).await?;

    let output = desk.expect("ok", TOOL, json!({})).await?;
    let first = json!({
        "source_ref": format!("processo:{}", longest.id),
        "legal_case_id": longest.id,
        "case_title": "Usucapião",
        "reason": "Limite do escritório",
        "last_movement_on": "2026-01-05",
        "days_without_movement": 180,
        "threshold_days": 60,
        "legal_date": null,
        "assigned_to_user": true,
    });
    assert_eq!(output.result["alerts"][0], first);
    assert_eq!(listed_and_restricted(&output), (2, 0));
    assert_eq!(output.touched_case_ids, [longest.id, shorter.id]);
    assert_eq!(output.citations[0].href, format!("/erp/juridico/cases/{}", longest.id));
    let output = desk.expect("ok", TOOL, json!({ "limit": 1 })).await?;
    assert_eq!(output.touched_case_ids, [longest.id]);
    assert_eq!(output.result["total"], 2);
    Ok(())
}

#[laravel::test]
async fn sealed_hidden_and_foreign_cases_stay_out(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin().await?;
    alert(&sealed_case(firm.id).await?, 90).await?;
    let other_firm = create!(Firm::factory() {}).await?;
    alert(&case(other_firm.id, "Caso vizinho").await?, 90).await?;

    let desk = Desk::open(&firm, &admin).await?;
    let output = desk.expect("ok", TOOL, json!({})).await?;
    assert_eq!(listed_and_restricted(&output), (0, 1));
    assert_not_disclosed(&output, &SEALED_TEXTS);
    assert!(output.touched_case_ids.is_empty());

    let member = member_with_permissions(&firm, &["agentes.usar", "law.cases.view"]).await?;
    let desk = Desk::open(&firm, &member).await?;
    let output = desk.expect("ok", TOOL, json!({})).await?;
    assert_eq!(listed_and_restricted(&output), (0, 0));

    let outsider = member_with_permissions(&firm, &["agentes.usar", "agenda.view"]).await?;
    let desk = Desk::open(&firm, &outsider).await?;
    desk.expect("denied", TOOL, json!({})).await?;
    Ok(())
}
