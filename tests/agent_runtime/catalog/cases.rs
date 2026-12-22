//! `buscar_processos`: which cases it finds, and what it says about a sealed one.

use super::{Desk, OPEN_NUMBER, SEALED_NUMBER, SEALED_TEXTS, assert_not_disclosed, sealed_case, setup_firm_and_admin};
use crate::common::members::member_with_permissions;
use app::models::{AgentToolCall, AgentToolCallCase, Contact, Firm, LegalCase};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::json;

const TOOL: &str = "buscar_processos";

#[laravel::test]
async fn finds_a_case_by_title_number_or_client(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let client = create!(Contact::factory() {
        firm_id: firm.id,
        contact_type: "client",
        name: "Construtora Aurora Ltda".to_string(),
    })
    .await?;
    let case = create!(LegalCase::factory() {
        firm_id: firm.id,
        title: "Cobrança de aluguéis do galpão sete".to_string(),
        case_number: Some(OPEN_NUMBER.to_string()),
        contact_id: Some(client.id),
    })
    .await?;
    let desk = Desk::open(&firm, &admin).await?;

    for query in ["galpão sete", OPEN_NUMBER, "Construtora Aurora"] {
        let output = desk.expect("ok", TOOL, json!({ "query": query })).await?;
        assert_eq!(output.result["found"], 1, "{query}: {}", output.result);
        let found = json!({
            "source_ref": format!("processo:{}", case.id),
            "id": case.id,
            "title": "Cobrança de aluguéis do galpão sete",
            "case_number": OPEN_NUMBER,
            "status": "active",
            "case_type": "judicial",
            "practice_area": null,
            "client": { "id": client.id, "name": "Construtora Aurora Ltda" },
        });
        assert_eq!(output.result["cases"][0], found);
        assert_eq!(output.citations[0].ref_key, format!("processo:{}", case.id));
        assert_eq!(output.citations[0].href, format!("/erp/juridico/cases/{}", case.id));
        assert_eq!(output.touched_case_ids, [case.id]);
    }
    let nothing = desk.expect("ok", TOOL, json!({ "query": "galpão oito" })).await?;
    assert_eq!(nothing.result, json!({ "found": 0, "cases": [] }));
    Ok(())
}

/// A title or a client's name never confirms that a sealed case exists. Its exact number does, and only that.
#[laravel::test]
async fn a_sealed_case_is_found_only_by_its_number_and_never_described(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let client = create!(Contact::factory() {
        firm_id: firm.id,
        name: "Cliente do Sigilo".to_string(),
    })
    .await?;
    let mut case = sealed_case(firm.id).await?;
    update!(case {
        contact_id: Some(client.id)
    })
    .await?;
    let desk = Desk::open(&firm, &admin).await?;

    for query in [
        SEALED_TEXTS[0],
        SEALED_TEXTS[2],
        SEALED_TEXTS[3],
        "Cliente do Sigilo",
        "Processo sigiloso",
    ] {
        let output = desk.expect("ok", TOOL, json!({ "query": query })).await?;
        assert_eq!(output.result["found"], 0, "{query}: {}", output.result);
        assert!(output.touched_case_ids.is_empty());
    }

    let output = desk.expect("ok", TOOL, json!({ "query": SEALED_NUMBER })).await?;
    let restricted = json!([{ "id": case.id, "restricted": true, "message": "Processo restrito" }]);
    assert_eq!(output.result["cases"], restricted);
    assert!(output.citations.is_empty());
    assert_not_disclosed(&output, &SEALED_TEXTS);
    assert_not_disclosed(&output, &["Cliente do Sigilo"]);
    Ok(())
}

/// What a call found is recorded with the run, so the run follows the secrecy of its cases later.
#[laravel::test]
async fn found_cases_are_recorded_as_touched_by_the_run(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let case = create!(LegalCase::factory() {
        firm_id: firm.id,
        title: "Despejo da loja doze".to_string(),
    })
    .await?;
    let desk = Desk::open(&firm, &admin).await?;
    desk.expect("ok", TOOL, json!({ "query": "loja doze" })).await?;

    let touched = AgentToolCallCase::query()
        .filter(AgentToolCallCase::run_id.eq(desk.run.id))
        .get()
        .await?;
    assert_eq!(
        touched.iter().map(|row| row.legal_case_id).collect::<Vec<_>>(),
        [case.id]
    );
    let recorded = AgentToolCall::query()
        .filter(AgentToolCall::run_id.eq(desk.run.id))
        .first_or_fail()
        .await?;
    // The search text may be a person's name, so it stays out of the plain column.
    assert_eq!(recorded.argument_ids_json, "{}");
    assert_eq!(recorded.tool_name, TOOL);
    assert_eq!(recorded.outcome, "ok");
    Ok(())
}

#[laravel::test]
async fn hidden_cases_and_other_firms_are_never_found(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let other_firm = create!(Firm::factory() {}).await?;
    create!(LegalCase::factory() {
        firm_id: other_firm.id,
        title: "Inventário da vizinha".to_string(),
    })
    .await?;
    create!(LegalCase::factory() {
        firm_id: firm.id,
        title: "Inventário reservado".to_string(),
        confidentiality_level: "confidencial".to_string(),
        responsible_user_id: Some(admin.id),
    })
    .await?;
    let sealed = sealed_case(firm.id).await?;
    let visible = create!(LegalCase::factory() {
        firm_id: firm.id,
        title: "Inventário comum".to_string(),
    })
    .await?;
    let member = member_with_permissions(&firm, &["agentes.usar", "law.cases.view"]).await?;
    let desk = Desk::open(&firm, &member).await?;

    let output = desk.expect("ok", TOOL, json!({ "query": "Inventário" })).await?;
    assert_eq!(output.touched_case_ids, [visible.id]);
    assert_eq!(output.result["found"], 1, "{}", output.result);
    let output = desk.expect("ok", TOOL, json!({ "query": SEALED_NUMBER })).await?;
    assert_eq!(
        output.result["found"], 0,
        "case {} leaked: {}",
        sealed.id, output.result
    );
    Ok(())
}

#[laravel::test]
async fn arguments_and_permission_are_checked(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin().await?;
    for number in 1..=12 {
        create!(LegalCase::factory() {
            firm_id: firm.id,
            title: format!("Lote trabalhista {number}"),
            status: if number == 12 { "closed" } else { "active" },
        })
        .await?;
    }
    let desk = Desk::open(&firm, &admin).await?;

    for (arguments, found) in [
        (json!({ "query": "Lote trabalhista" }), 10),
        (json!({ "query": "Lote trabalhista", "limit": 99 }), 10),
        (json!({ "query": "Lote trabalhista", "limit": 0 }), 1),
        (json!({ "query": "Lote trabalhista", "limit": 3 }), 3),
        (json!({ "query": "Lote trabalhista", "status": "closed" }), 1),
        (json!({ "query": "Lote trabalhista", "status": "CLOSED" }), 1),
    ] {
        let output = desk.expect("ok", TOOL, arguments.clone()).await?;
        assert_eq!(output.result["found"], found, "{arguments}");
    }
    for arguments in [
        json!({}),
        json!({ "query": "   " }),
        json!({ "query": null }),
        json!({ "query": "Lote", "status": "ganho" }),
    ] {
        desk.expect("error", TOOL, arguments).await?;
    }

    let outsider = member_with_permissions(&firm, &["agentes.usar"]).await?;
    let desk = Desk::open(&firm, &outsider).await?;
    let output = desk.expect("denied", TOOL, json!({ "query": "Lote" })).await?;
    assert_not_disclosed(&output, &["Lote trabalhista"]);
    Ok(())
}
