use super::{TITLE, fixture, logs, years_ago};
use app::models::{LegalCase, Publication};
use app::services::retention;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::civil;
use serde_json::json;

fn erasure_path(case_id: i64) -> String {
    format!("/erp/juridico/cases/{case_id}/pedidos-eliminacao")
}

/// A case archived on `closed_on`, so its retention period runs from that date.
async fn seed_archived_case(firm_id: i64, closed_on: civil::Date) -> laravel::Result<LegalCase> {
    create!(LegalCase::factory() {
        firm_id: firm_id,
        status: "archived",
        closed_on: Some(closed_on),
    })
    .await
}

#[laravel::test]
async fn an_erasure_request_is_refused_and_logged_while_the_period_runs(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    let open = create!(LegalCase::factory() { firm_id: f.firm_a.id }).await?;
    let closed_on = years_ago(2);
    let archived = seed_archived_case(f.firm_a.id, closed_on).await?;

    for legal_case in [&open, &archived, &f.sealed] {
        app.post(erasure_path(legal_case.id))
            .acting_as(&f.admin_a)
            .form([("received_on", "2026-12-01")])
            .await
            .assert_redirect();
    }

    let refusals = logs("lgpd.erasure_refused").await?;
    assert_eq!(refusals.len(), 3);
    assert_eq!(refusals[0].subject_id, Some(open.id));
    assert_eq!(refusals[0].metadata["reason"], json!("retention_not_started"));
    assert_eq!(refusals[0].metadata["received_on"], json!("2026-12-01"));
    assert_eq!(refusals[1].metadata["reason"], json!("retention_period_running"));
    assert_eq!(
        refusals[1].metadata["retained_until"],
        json!(retention::retention_ends_on(closed_on).to_string())
    );
    assert!(
        refusals[1].metadata["legal_basis"]
            .as_str()
            .is_some_and(|b| b.contains("art. 7º VI"))
    );
    // A sealed case's refusal holds no case text.
    assert!(
        !serde_json::to_string(&refusals[2].metadata)
            .expect("json")
            .contains(TITLE)
    );

    Ok(())
}

#[laravel::test]
async fn an_erasure_request_after_the_period_purges_the_case_now(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    let archived = create!(LegalCase::factory() {
        firm_id: f.firm_a.id,
        status: "closed",
        closed_on: Some(years_ago(6)),
    })
    .await?;
    let publication = create!(Publication::factory() {
        firm_id: f.firm_a.id,
        legal_case_id: Some(archived.id),
        status: "matched",
    })
    .await?;

    app.post(erasure_path(archived.id))
        .acting_as(&f.admin_a)
        .form([("received_on", "2026-12-01")])
        .await
        .assert_redirect();

    assert!(
        Publication::find_or_fail(publication.id)
            .await?
            .content_purged_at
            .is_some()
    );
    let fulfilled = logs("lgpd.erasure_fulfilled").await?;
    assert_eq!(fulfilled.len(), 1);
    assert_eq!(fulfilled[0].metadata["publications_scrubbed"], json!(1));

    Ok(())
}

#[laravel::test]
async fn erasure_requests_need_the_permission_and_a_visible_case(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    let open = create!(LegalCase::factory() { firm_id: f.firm_a.id }).await?;

    // Without `law.erasure_requests.manage`.
    app.post(erasure_path(open.id))
        .acting_as(&f.outsider)
        .form([("received_on", "2026-12-01")])
        .await
        .assert_forbidden();
    // Another firm's case, and a sealed case the user can't see: 404.
    app.post(erasure_path(open.id))
        .acting_as(&f.admin_b)
        .form([("received_on", "2026-12-01")])
        .await
        .assert_not_found();
    app.post(erasure_path(f.sealed.id))
        .acting_as(&f.outsider)
        .form([("received_on", "2026-12-01")])
        .await
        .assert_not_found();
    // The date is required.
    app.post(erasure_path(open.id))
        .acting_as(&f.admin_a)
        .form([("received_on", "")])
        .await
        .assert_invalid(&["received_on"]);
    assert!(logs("lgpd.erasure_refused").await?.is_empty());

    Ok(())
}
