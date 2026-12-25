//! A firm of a normal size is compared completely, and one record that cannot be read does not stop the rest (#519).

use app::config::services::CrmConflicts;
use laravel::db;
use laravel::testing::prelude::*;

use super::cases::{CLIENT, check, form, register, status};
use super::matrix::case_of;
use super::{client, seeded};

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
