//! `listar_publicacoes_novas`: the module's own "new" (waiting for triage and never opened), over open cases.

use super::{Desk, assert_not_disclosed, sealed_case, setup_firm_and_admin};
use crate::common::members::member_with_permissions;
use crate::common::parse::date;
use app::models::{Firm, LegalCase, Publication};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

const TOOL: &str = "listar_publicacoes_novas";

/// A publication waiting for triage; `day` is when the court made it available.
async fn seed_new(firm_id: i64, case_id: Option<i64>, text: &str, day: &str) -> laravel::Result<Publication> {
    create!(Publication::factory() {
        firm_id: firm_id,
        legal_case_id: case_id,
        status: if case_id.is_some() { "matched" } else { "unmatched" },
        raw_text: text.to_string(),
        availability_date: date(day),
    })
    .await
}

#[laravel::test]
async fn lists_unopened_publications_of_open_cases_newest_first(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let case = create!(LegalCase::factory() { firm_id: firm.id, title: "Ação monitória".to_string() }).await?;
    let older = seed_new(firm.id, Some(case.id), "Intimação antiga", "2026-12-01").await?;
    let newer = seed_new(firm.id, Some(case.id), "Intimação recente", "2026-12-03").await?;
    seed_new(firm.id, None, "Texto sem processo", "2026-12-04").await?;
    create!(Publication::factory() {
        firm_id: firm.id,
        legal_case_id: Some(case.id),
        status: "matched",
        raw_text: "Já aberta".to_string(),
        seen_at: Some(laravel::now().timestamp()),
    })
    .await?;
    create!(Publication::factory().dismissed() { firm_id: firm.id, raw_text: "Descartada".to_string() }).await?;
    let desk = Desk::open(&firm, &admin).await?;

    let output = desk.expect("ok", TOOL, json!({})).await?;
    let result = &output.result;
    let counts = json!([result["total"], result["unlinked_count"], result["restricted_count"]]);
    assert_eq!(counts, json!([2, 1, 0]));
    let [first, second] = [&result["publications"][0], &result["publications"][1]];
    assert_eq!((&first["id"], &second["id"]), (&json!(newer.id), &json!(older.id)));
    assert_eq!(first["source_ref"], format!("publicacao:{}", newer.id));
    assert_eq!(first["excerpt"], "Intimação recente");
    assert_eq!(
        (&first["legal_case_id"], &first["case_title"]),
        (&json!(case.id), &json!("Ação monitória"))
    );
    assert_not_disclosed(&output, &["Texto sem processo", "Já aberta", "Descartada"]);
    assert_eq!(
        output.citations[0].href,
        format!("/erp/juridico/publicacoes/{}", newer.id)
    );
    let touched = ("publication".to_string(), newer.id, Some(case.id));
    assert!(output.touched_sources.contains(&touched));
    Ok(())
}

/// Listing is not reading: only a person who opens a publication takes it off the list.
#[laravel::test]
async fn listed_publications_stay_new_and_the_limit_keeps_the_total(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let case = create!(LegalCase::factory() { firm_id: firm.id }).await?;
    seed_new(firm.id, Some(case.id), "Intimação antiga", "2026-12-01").await?;
    let newer = seed_new(firm.id, Some(case.id), "Intimação recente", "2026-12-03").await?;
    let desk = Desk::open(&firm, &admin).await?;

    for _ in 0..2 {
        let output = desk.expect("ok", TOOL, json!({ "limit": 1 })).await?;
        assert_eq!(output.result["publications"].as_array().map(Vec::len), Some(1));
        assert_eq!(output.result["publications"][0]["id"], newer.id);
        assert_eq!(output.result["total"], 2);
    }
    assert!(Publication::find_or_fail(newer.id).await?.seen_at.is_none());
    Ok(())
}

#[laravel::test]
async fn publications_of_sealed_cases_are_only_counted(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let sealed = sealed_case(firm.id).await?;
    seed_new(firm.id, Some(sealed.id), "INTIMACAO_EM_SEGREDO", "2026-12-02").await?;
    let desk = Desk::open(&firm, &admin).await?;

    let output = desk.expect("ok", TOOL, json!({})).await?;
    assert_eq!(output.result["publications"], json!([]));
    assert_eq!(output.result["restricted_count"], 1);
    assert_not_disclosed(&output, &["INTIMACAO_EM_SEGREDO"]);
    assert!(output.touched_case_ids.is_empty() && output.touched_sources.is_empty());
    Ok(())
}

#[laravel::test]
async fn hidden_cases_other_firms_and_a_missing_permission_give_nothing(_: Application) -> laravel::Result<()> {
    let (firm, _, _) = setup_firm_and_admin().await?;
    let sealed = sealed_case(firm.id).await?;
    seed_new(firm.id, Some(sealed.id), "INTIMACAO_EM_SEGREDO", "2026-12-02").await?;
    let other_firm = create!(Firm::factory() {}).await?;
    seed_new(other_firm.id, None, "Publicação vizinha", "2026-12-02").await?;

    // The member is not on the sealed case's list, so not even the count tells them about it.
    let keys = ["agentes.usar", "law.cases.view", "law.publications.view"];
    let member = member_with_permissions(&firm, &keys).await?;
    let desk = Desk::open(&firm, &member).await?;
    let output = desk.expect("ok", TOOL, json!({})).await?;
    let result = &output.result;
    let counts = json!([result["total"], result["unlinked_count"], result["restricted_count"]]);
    assert_eq!(counts, json!([0, 0, 0]));

    let outsider = member_with_permissions(&firm, &["agentes.usar", "law.cases.view"]).await?;
    let desk = Desk::open(&firm, &outsider).await?;
    desk.expect("denied", TOOL, json!({})).await?;
    Ok(())
}
