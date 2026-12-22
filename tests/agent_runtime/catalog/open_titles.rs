//! `listar_titulos_abertos`: the open titles one by one, without their description and without those of restricted cases.

use super::finance::{DESCRIPTION, PAYABLE, RECEIVABLE, receive, seed_linked_title};
use super::{
    Desk, WEDNESDAY, assert_not_disclosed, case_and_client, listed_and_restricted, sealed_case, setup_firm_and_admin,
};
use crate::common::members::member_with_permissions;
use crate::common::parse::instant;
use app::models::{Firm, LegalCase};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

const TOOL: &str = "listar_titulos_abertos";
const NO_LINKS: (Option<i64>, Option<i64>) = (None, None);

fn ids(result: &Value) -> Vec<i64> {
    let titles = result["titles"].as_array().expect("titles");
    titles.iter().filter_map(|title| title["id"].as_i64()).collect()
}

#[laravel::test]
async fn lists_open_titles_with_their_balance(app: Application) -> laravel::Result<()> {
    app.travel_to(instant(WEDNESDAY));
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let (case, client) = case_and_client(firm.id).await?;
    let partial = seed_linked_title(firm.id, &admin, RECEIVABLE, ("2029-03-20", 150_000), NO_LINKS).await?;
    receive(firm.id, &admin, partial, 26_544).await?;
    let links = (Some(client.id), Some(case.id));
    let overdue = seed_linked_title(firm.id, &admin, RECEIVABLE, ("2029-03-01", 100_000), links).await?;
    let desk = Desk::open(&firm, &admin).await?;

    let output = desk.expect("ok", TOOL, json!({ "kind": "receber" })).await?;
    assert_eq!(ids(&output.result), [overdue, partial]);
    let first = json!({
        "source_ref": format!("titulo:{overdue}"),
        "id": overdue,
        "category": "Honorários contratuais",
        "contact": { "id": client.id, "name": "Marina Prado" },
        "due_on": "2029-03-01",
        "overdue": true,
        "outstanding": "R$ 1.000,00",
        "installment": null,
        "legal_case_id": case.id,
        "case_title": "Ação de despejo",
    });
    assert_eq!(output.result["titles"][0], first);
    assert_eq!(output.result["titles"][1]["outstanding"], "R$ 1.234,56");
    assert_not_disclosed(&output, &[DESCRIPTION, "Quintana"]);
    assert_eq!(output.touched_case_ids, [case.id]);
    assert_eq!(output.touched_sources, [("contact".to_string(), client.id, None)]);
    Ok(())
}

#[laravel::test]
async fn filters_by_kind_lateness_and_number(app: Application) -> laravel::Result<()> {
    app.travel_to(instant(WEDNESDAY));
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let overdue = seed_linked_title(firm.id, &admin, RECEIVABLE, ("2029-03-01", 100_000), NO_LINKS).await?;
    seed_linked_title(firm.id, &admin, RECEIVABLE, ("2029-03-20", 150_000), NO_LINKS).await?;
    let rent = seed_linked_title(firm.id, &admin, PAYABLE, ("2029-03-14", 320_000), NO_LINKS).await?;
    let desk = Desk::open(&firm, &admin).await?;

    let payable = desk.expect("ok", TOOL, json!({ "kind": "pagar" })).await?;
    assert_eq!(ids(&payable.result), [rent]);
    let late = desk
        .expect("ok", TOOL, json!({ "kind": "receber", "overdue_only": true }))
        .await?;
    assert_eq!(ids(&late.result), [overdue]);
    let one = desk
        .expect("ok", TOOL, json!({ "kind": "receber", "limit": 1 }))
        .await?;
    assert_eq!((ids(&one.result), &one.result["total"]), (vec![overdue], &json!(2)));
    Ok(())
}

#[laravel::test]
async fn titles_of_restricted_cases_are_only_counted(app: Application) -> laravel::Result<()> {
    app.travel_to(instant(WEDNESDAY));
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let (_, client) = case_and_client(firm.id).await?;
    let sealed = sealed_case(firm.id).await?;
    let hidden = create!(LegalCase::factory() {
        firm_id: firm.id,
        title: "Inventário reservado".to_string(),
        confidentiality_level: "confidencial".to_string(),
        responsible_user_id: Some(admin.id),
    })
    .await?;
    for (case_id, cents) in [(sealed.id, 777_700), (hidden.id, 888_800)] {
        let links = (Some(client.id), Some(case_id));
        seed_linked_title(firm.id, &admin, RECEIVABLE, ("2029-03-20", cents), links).await?;
    }

    let desk = Desk::open(&firm, &admin).await?;
    let output = desk.expect("ok", TOOL, json!({ "kind": "receber" })).await?;
    assert_eq!(listed_and_restricted(&output), (1, 1));
    assert_eq!(output.touched_case_ids, [hidden.id]);
    assert_not_disclosed(&output, &["7.777,00", "EM_SEGREDO"]);

    let accountant = member_with_permissions(&firm, &["agentes.usar", "finance.view", "law.cases.view"]).await?;
    let desk = Desk::open(&firm, &accountant).await?;
    let output = desk.expect("ok", TOOL, json!({ "kind": "receber" })).await?;
    assert_eq!(listed_and_restricted(&output), (0, 2));
    assert_not_disclosed(&output, &["8.888,00", "reservado", "Marina"]);
    assert!(output.touched_case_ids.is_empty() && output.touched_sources.is_empty());
    Ok(())
}

#[laravel::test]
async fn the_kind_the_permission_and_the_firm_are_checked(app: Application) -> laravel::Result<()> {
    app.travel_to(instant(WEDNESDAY));
    let (firm, admin, _) = setup_firm_and_admin().await?;
    seed_linked_title(firm.id, &admin, RECEIVABLE, ("2029-03-20", 150_000), NO_LINKS).await?;
    let desk = Desk::open(&firm, &admin).await?;
    for arguments in [json!({}), json!({ "kind": "todos" })] {
        desk.expect("error", TOOL, arguments).await?;
    }

    let outsider = member_with_permissions(&firm, &["agentes.usar", "law.cases.view"]).await?;
    let desk = Desk::open(&firm, &outsider).await?;
    let output = desk.expect("denied", TOOL, json!({ "kind": "receber" })).await?;
    assert_not_disclosed(&output, &["R$"]);

    let other_firm = create!(Firm::factory() {}).await?;
    let neighbour = member_with_permissions(&other_firm, &["agentes.usar", "finance.view"]).await?;
    let desk = Desk::open(&other_firm, &neighbour).await?;
    let output = desk.expect("ok", TOOL, json!({ "kind": "receber" })).await?;
    assert_eq!(listed_and_restricted(&output), (0, 0));
    Ok(())
}
