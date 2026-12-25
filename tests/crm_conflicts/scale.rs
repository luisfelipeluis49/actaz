//! A firm of a normal size is compared completely, and one record that cannot be read does not stop the rest (#519).

use app::config::services::CrmConflicts;
use app::services::crm_conflicts;
use laravel::db;
use laravel::testing::prelude::*;

use super::cases::{CLIENT, check, clear, form, register, status};
use super::matrix::case_of;
use super::{JUSTIFICATION, client, opportunity, path, seeded, stage};

/// The time is the guard of daily work. This build is not optimized, so here it is out of the way.
fn without_time_limit() -> Application {
    app::testing::configure()
        .with_env("CRM_CONFLICT_TIME_LIMIT_MS", "120000")
        .create()
}

/// 4,000 cases with a client and an opposing party, and 4,000 other clients: 16,000 rows in three sources.
async fn fill(firm_id: i64) -> laravel::Result<()> {
    db::query!(
        "WITH person AS (
             INSERT INTO contacts (firm_id, contact_type, status, source, name, created_at, updated_at)
             SELECT {firm_id}, 'client', 'inactive', 'outro', 'Pessoa ' || md5(n::text), now(), now()
             FROM generate_series(1, 8000) AS n RETURNING id)
         INSERT INTO legal_cases
             (firm_id, contact_id, title, status, case_type, opposing_party, created_at, updated_at)
         SELECT {firm_id}, id, 'Processo', 'active', 'extrajudicial', 'Parte ' || md5(id::text), now(), now()
         FROM person ORDER BY id LIMIT 4000"
    )
    .statement()
    .await?;
    Ok(())
}

/// The first release read 10,000 rows from all sources together, so such a firm never got an answer.
#[laravel::test(app = without_time_limit)]
async fn a_firm_with_thousands_of_cases_gets_a_complete_check(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded().await?;
    fill(firm.id).await?;
    let clear = register(&app, &admin, form("Zuleica Wanderley Xisto")).await?;
    assert_eq!(status(&clear).await?.as_deref(), Some("clear"));

    // The newest record of a source is read last.
    let known = client(firm.id, CLIENT).await?;
    let case = register(&app, &admin, form(CLIENT)).await?;
    check(&app, &admin, &case)
        .await
        .assert_json_path("status", "possible")
        .assert_json_path("report.message", json!(null))
        .assert_json_path("report.hits.0.contact_id", known.id)
        .assert_json_count_at("report.hits", 1);
    let max_rows = laravel::config().section::<CrmConflicts>().max_rows;
    assert!(max_rows >= 10 * 10_000, "ten times the cases of a large firm");
    Ok(())
}

/// A sealed case whose text no key opens: everybody else is compared, and the page says that something is missing.
#[laravel::test]
async fn an_unreadable_record_is_skipped_and_told(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded().await?;
    let broken = case_of(firm.id, None, "Tomé Brandão Quevedo").await?;
    db::query!(
        "UPDATE legal_cases SET is_sealed = true, opposing_party = NULL, sealed_text = 'no ciphertext'
         WHERE id = {broken.id}"
    )
    .update()
    .await?;
    let person = client(firm.id, "Noêmia Valverde Rocha").await?;
    let mut own = form("Zuleica Wanderley Xisto");
    own["contact_id"] = json!(person.id);
    let case = register(&app, &admin, own.clone()).await?;
    assert_eq!(status(&case).await?.as_deref(), Some("partial"));
    check(&app, &admin, &case)
        .await
        .assert_ok()
        .assert_json_path("report.unreadable_record", true)
        .assert_json_path("report.message", json!(null))
        .assert_json_count_at("report.hits", 0);

    client(firm.id, CLIENT).await?;
    own["opposing_party"] = json!(CLIENT);
    let other = register(&app, &admin, own).await?;
    check(&app, &admin, &other)
        .await
        .assert_json_path("status", "possible")
        .assert_json_path("report.unreadable_record", true)
        .assert_json_count_at("report.hits", 1);
    Ok(())
}

/// The opposing party of the checked case itself. A reason answers for the matches that were found, not for that party,
/// so the case is never released: the check stays open until somebody can read or replace the text.
#[laravel::test]
async fn an_unreadable_party_of_the_case_itself_leaves_the_check_open(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded().await?;
    let person = client(firm.id, "Noêmia Valverde Rocha").await?;
    case_of(firm.id, None, "Noêmia Valverde Rocha").await?;
    let mut own = form("Zuleica Wanderley Xisto");
    own["contact_id"] = json!(person.id);
    let case = register(&app, &admin, own).await?;
    set_sealed_text(case.id, true).await?;

    let checked = check(&app, &admin, &case).await;
    checked
        .assert_ok()
        .assert_json_path("status", "possible")
        .assert_json_path("report.unreadable_record", true)
        .assert_json_path("report.unnamed_party", false)
        .assert_json_count_at("report.hits", 1);
    let snapshot = checked.json()["report"]["snapshot"].clone();
    clear(&app, &admin, &case, &snapshot, JUSTIFICATION)
        .await
        .assert_ok()
        .assert_json_path("status", "partial");
    assert_eq!(status(&case).await?.as_deref(), Some("partial"));
    check(&app, &admin, &case)
        .await
        .assert_json_path("status", "partial")
        .assert_json_path("report.unreadable_record", true);
    Ok(())
}

/// Without a client nothing else is compared, but the case has a party that nobody could read: that is no empty check.
#[laravel::test]
async fn an_unreadable_case_without_a_client_is_no_empty_check(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded().await?;
    let case = case_of(firm.id, None, "Zuleica Wanderley Xisto").await?;
    set_sealed_text(case.id, true).await?;
    check(&app, &admin, &case)
        .await
        .assert_ok()
        .assert_json_path("status", "partial")
        .assert_json_path("report.unreadable_record", true)
        .assert_json_path("report.unnamed_party", false);
    assert_eq!(status(&case).await?.as_deref(), Some("partial"));
    Ok(())
}

/// Nobody knows whom the unread record names, so the opportunity is not won until it can be read.
#[laravel::test]
async fn an_unreadable_record_refuses_the_win(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded().await?;
    let broken = case_of(firm.id, None, "Tomé Brandão Quevedo").await?;
    set_sealed_text(broken.id, true).await?;
    let (_, id) = opportunity(firm.id, "Noêmia Valverde Rocha").await?;
    let won = json!({"stage_id": stage(firm.id, "won").await?});
    let win = || app.patch(path(id, "etapa")).acting_as(&admin).json(won.clone());

    let refused = win().await;
    refused
        .assert_status(409)
        .assert_json_path("unresolved", false)
        .assert_json_path("unreadable_record", true);
    assert!(refused.json()["message"].as_str().unwrap().contains("Avise o suporte"));
    app.assert_database_has("opportunities", json!({"id": id, "status": "open"}))
        .await;
    app.assert_database_has(
        "activity_log",
        json!({"firm_id": firm.id, "subject_id": id, "action": "opportunity.conflict_blocked"}),
    )
    .await;

    set_sealed_text(broken.id, false).await?;
    win().await.assert_redirect();
    app.assert_database_has("opportunities", json!({"id": id, "status": "won"}))
        .await;
    Ok(())
}

async fn set_sealed_text(case_id: i64, is_sealed: bool) -> laravel::Result<()> {
    let text = is_sealed.then_some("no ciphertext");
    db::query!(
        "UPDATE legal_cases SET is_sealed = {is_sealed}, opposing_party = NULL, sealed_text = {text}
         WHERE id = {case_id}"
    )
    .update()
    .await?;
    Ok(())
}

/// Somebody without an opportunity, before the office takes them as a client: only the person is compared.
#[laravel::test]
async fn a_contact_without_an_opportunity_can_be_checked(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _) = seeded().await?;
    case_of(firm.id, None, "Zuleica Wanderley Xisto e outros").await?;
    let person = client(firm.id, "Zuleica Wanderley Xisto").await?;
    let found = json!(crm_conflicts::screen(&person, &admin, false).await?.report);
    assert_eq!(found["hits"][0]["source"], "case_opponent");
    assert_eq!(found["hits"][0]["side"], "contact");
    assert_eq!(
        (&found["unresolved"], &found["can_clear"]),
        (&json!(true), &json!(false))
    );
    let other = client(firm.id, "Noêmia Valverde Rocha").await?;
    assert!(!crm_conflicts::screen(&other, &admin, false).await?.report.unresolved);
    app.assert_database_has(
        "activity_log",
        json!({"firm_id": firm.id, "subject_type": "contact", "subject_id": other.id,
            "action": "contact.conflict_checked"}),
    )
    .await;
    Ok(())
}
