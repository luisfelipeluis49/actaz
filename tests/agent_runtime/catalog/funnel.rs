//! `resumo_funil` and `listar_follow_ups`: the board in numbers, and whom to get back to.

use super::{Desk, assert_not_disclosed, setup_firm_and_admin};
use crate::common::members::{member, member_with_permissions};
use app::models::{Contact, Firm};
use laravel::db::query;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

/// A contact with an opportunity in the first stage and one follow-up, which `membership_id` is responsible for.
async fn seed_follow_up(
    firm_id: i64,
    name: &str,
    (status, due_on): (&str, &str),
    membership_id: Option<i64>,
) -> laravel::Result<Contact> {
    let contact = create!(Contact::factory() { firm_id: firm_id, name: name.to_string() }).await?;
    let opportunity_id = query!(
        "INSERT INTO opportunities (firm_id, contact_id, stage_id, title, responsible_member_id)
         SELECT {firm_id}, {contact.id}, id, 'Atendimento inicial', {membership_id} FROM funnel_stages
         WHERE firm_id = {firm_id} AND kind = 'open' ORDER BY position LIMIT 1 RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .expect("an open stage");
    query!(
        "INSERT INTO follow_ups (firm_id, opportunity_id, contact_id, sequence, due_on, status, responsible_member_id,
                                 reminded_at, cancel_reason, cancelled_at)
         SELECT {firm_id}, {opportunity_id}, {contact.id}, 1, {due_on}::date, status, {membership_id},
                CASE status WHEN 'due' THEN now() END,
                CASE status WHEN 'cancelled' THEN 'replied' END,
                CASE status WHEN 'cancelled' THEN now() END
         FROM (VALUES ({status}::text)) AS seed (status)"
    )
    .statement()
    .await?;
    Ok(contact)
}

fn names(result: &Value) -> Vec<&str> {
    let rows = result["follow_ups"].as_array().expect("follow-ups");
    rows.iter().filter_map(|row| row["contact"]["name"].as_str()).collect()
}

#[laravel::test]
async fn the_funnel_is_counted_without_names(_: Application) -> laravel::Result<()> {
    let firm = create!(Firm::factory() {}).await?;
    let user = member_with_permissions(&firm, &["agentes.usar", "crm.contacts.view"]).await?;
    seed_follow_up(firm.id, "Bruna Teles", ("due", "2026-12-01"), None).await?;
    seed_follow_up(firm.id, "Caio Reis", ("pending", "2026-12-30"), None).await?;
    let neighbour = create!(Firm::factory() {}).await?;
    seed_follow_up(neighbour.id, "Vizinho", ("due", "2026-12-01"), None).await?;
    let desk = Desk::open(&firm, &user).await?;

    let output = desk.expect("ok", "resumo_funil", json!({})).await?;
    let stages = output.result["stages"].as_array().expect("stages");
    assert_eq!(stages.len(), 6, "every column of the board");
    let first = json!({ "stage": "Novo", "kind": "open", "opportunities": 2, "with_follow_up_due": 1 });
    assert_eq!(stages[0], first);
    assert_eq!(stages[1]["opportunities"], 0);
    assert_eq!(output.citations[0].href, "/erp/crm/funil");
    assert_not_disclosed(&output, &["Bruna", "Caio"]);
    Ok(())
}

#[laravel::test]
async fn the_funnel_may_be_asked_for_one_kind_of_stage(_: Application) -> laravel::Result<()> {
    let firm = create!(Firm::factory() {}).await?;
    let user = member_with_permissions(&firm, &["agentes.usar", "crm.contacts.view"]).await?;
    let desk = Desk::open(&firm, &user).await?;
    for (kind, expected) in [("open", 4), ("won", 1), ("lost", 1)] {
        let output = desk.expect("ok", "resumo_funil", json!({ "kind": kind })).await?;
        let stages = output.result["stages"].as_array().expect("stages");
        assert_eq!(stages.len(), expected, "{kind}");
        assert!(stages.iter().all(|stage| stage["kind"] == kind));
    }
    desk.expect("error", "resumo_funil", json!({ "kind": "arquivada" }))
        .await?;
    Ok(())
}

#[laravel::test]
async fn follow_ups_are_the_users_own(_: Application) -> laravel::Result<()> {
    let firm = create!(Firm::factory() {}).await?;
    let user = member_with_permissions(&firm, &["agentes.usar", "crm.contacts.view"]).await?;
    let mine = Some(member(firm.id, user.id).await?);
    let later = seed_follow_up(firm.id, "Bruna Teles", ("pending", "2026-12-30"), mine).await?;
    let due = seed_follow_up(firm.id, "Caio Reis", ("due", "2026-12-01"), mine).await?;
    seed_follow_up(firm.id, "Já respondeu", ("cancelled", "2026-11-01"), mine).await?;
    seed_follow_up(firm.id, "De outra pessoa", ("due", "2026-12-02"), None).await?;

    let desk = Desk::open(&firm, &user).await?;
    let output = desk.expect("ok", "listar_follow_ups", json!({})).await?;
    let first = json!({
        "source_ref": format!("contato:{}", due.id),
        "contact": { "id": due.id, "name": "Caio Reis" },
        "due_on": "2026-12-01",
        "due": true,
        "sequence": 1,
    });
    assert_eq!(output.result["follow_ups"][0], first);
    assert_eq!(names(&output.result), ["Caio Reis", "Bruna Teles"]);
    assert_eq!(
        (&output.result["total"], &output.result["due_count"]),
        (&json!(2), &json!(1))
    );
    let sources = [
        ("contact".to_string(), due.id, None),
        ("contact".to_string(), later.id, None),
    ];
    assert_eq!(output.touched_sources, sources);

    let output = desk.expect("ok", "listar_follow_ups", json!({ "limit": 1 })).await?;
    assert_eq!(
        (names(&output.result), &output.result["total"]),
        (vec!["Caio Reis"], &json!(2))
    );
    Ok(())
}

/// The follow-ups page's own rule: an Administrator sees the whole firm's.
#[laravel::test]
async fn an_administrator_sees_the_follow_ups_of_the_firm(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin().await?;
    seed_follow_up(firm.id, "De outra pessoa", ("due", "2020-12-02"), None).await?;
    let neighbour = create!(Firm::factory() {}).await?;
    seed_follow_up(neighbour.id, "Vizinho", ("due", "2020-12-01"), None).await?;
    let desk = Desk::open(&firm, &admin).await?;
    let output = desk.expect("ok", "listar_follow_ups", json!({})).await?;
    let seen = names(&output.result);
    assert_eq!(
        seen.first(),
        Some(&"De outra pessoa"),
        "the one due for longest comes first"
    );
    assert!(!seen.contains(&"Vizinho"));
    Ok(())
}

#[laravel::test]
async fn the_crm_permission_is_required(_: Application) -> laravel::Result<()> {
    let (firm, _, _) = setup_firm_and_admin().await?;
    seed_follow_up(firm.id, "Caio Reis", ("due", "2026-12-01"), None).await?;
    let outsider = member_with_permissions(&firm, &["agentes.usar", "law.cases.view"]).await?;
    let desk = Desk::open(&firm, &outsider).await?;
    for tool in ["resumo_funil", "listar_follow_ups"] {
        let output = desk.expect("denied", tool, json!({})).await?;
        assert_not_disclosed(&output, &["Caio"]);
    }
    Ok(())
}
