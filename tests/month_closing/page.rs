use super::{Office, PAGE, june, office};
use crate::common::finance::user;
use app::models::User;
use app::services::{finance, month_closing};
use laravel::db::query;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::json;

const REOPEN: &str = "/erp/financeiro/fechamento/reaberturas";

/// A person of the firm with these rights only.
async fn person(office: &Office, keys: &[&str]) -> laravel::Result<User> {
    let person = user("colaborador").await?;
    let profile = query!("SELECT profile_id FROM firm_user WHERE firm_id={office.firm.id} AND user_id={person.id}")
        .scalar::<i64>()
        .await?
        .expect("the profile");
    for &key in keys {
        query!("INSERT INTO profile_permission(profile_id,permission_id) SELECT {profile},id FROM permissions WHERE key={key} ON CONFLICT DO NOTHING")
            .insert()
            .await?;
    }
    Ok(person)
}

async fn close(app: &Application, office: &Office, who: &User) -> laravel::Result<TestResponse> {
    let digest = month_closing::review(office.firm.id, june()).await?.digest;
    Ok(app
        .post(PAGE)
        .acting_as(who)
        .json(json!({"month":"2027-06","digest":digest}))
        .await)
}

async fn is_closed(office: &Office) -> laravel::Result<bool> {
    Ok(!finance::closed_months(office.firm.id).await?.is_empty())
}

#[laravel::test]
async fn the_page_shows_the_month_and_what_the_person_may_do(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    office.rent(5_000, "2027-05-15", "2027-05-01").await?;
    let page = app.get(PAGE).acting_as(&office.admin).await;
    page.assert_ok().assert_header("cache-control", "private, no-store");
    let page = page.assert_inertia();
    assert_eq!(
        page.prop("review.month").unwrap(),
        "2027-09",
        "the last month that ended"
    );
    assert_eq!(page.prop("review.earlier_open").unwrap(), &json!(["2027-05"]));
    assert_eq!(page.prop("months").unwrap().as_array().map(Vec::len), Some(12));
    assert_eq!(page.prop("can_close").unwrap(), true);
    assert_eq!(page.prop("can_reopen").unwrap(), true);

    let reader = person(&office, &["finance.view"]).await?;
    let page = app
        .get("/erp/financeiro/fechamento?month=2027-06")
        .acting_as(&reader)
        .await;
    let page = page.assert_ok().assert_inertia();
    assert_eq!(page.prop("review.month").unwrap(), "2027-06");
    assert!(page.prop("review.estimate").unwrap().is_null(), "no right to the taxes");
    assert_eq!(page.prop("can_close").unwrap(), false);
    assert_eq!(page.prop("can_reopen").unwrap(), false);
    Ok(())
}

#[laravel::test]
async fn closing_asks_for_the_rights_to_the_finances_and_to_the_taxes(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let stranger = person(&office, &[]).await?;
    app.get(PAGE).acting_as(&stranger).await.assert_status(403);
    close(&app, &office, &stranger).await?.assert_status(403);
    let manager = person(&office, &["finance.view", "finance.manage"]).await?;
    close(&app, &office, &manager).await?.assert_status(403);
    assert!(!is_closed(&office).await?, "the tax estimate would be closed too");
    let both = person(&office, &["impostos.ver", "impostos.gerir"]).await?;
    close(&app, &office, &both)
        .await?
        .assert_redirect_to("/erp/financeiro/fechamento?month=2027-06");
    assert!(is_closed(&office).await?);
    Ok(())
}

#[laravel::test]
async fn only_an_administrator_reopens_and_says_why(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let manager = person(
        &office,
        &["finance.view", "finance.manage", "impostos.ver", "impostos.gerir"],
    )
    .await?;
    close(&app, &office, &manager).await?.assert_redirect();
    let reopen = json!({"month":"2027-06","reason":"Nota errada"});
    app.post(REOPEN)
        .acting_as(&manager)
        .json(reopen.clone())
        .await
        .assert_status(403);
    app.post(REOPEN)
        .acting_as(&office.admin)
        .json(json!({"month":"2027-06","reason":" "}))
        .await
        .assert_status(422);
    assert!(is_closed(&office).await?);
    app.post(REOPEN)
        .acting_as(&office.admin)
        .json(reopen)
        .await
        .assert_redirect_to("/erp/financeiro/fechamento?month=2027-06");
    assert!(!is_closed(&office).await?);
    Ok(())
}

/// The figures of the page are part of the request: a change in between asks the person to look again.
#[laravel::test]
async fn figures_that_changed_are_not_closed(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    let digest = month_closing::review(office.firm.id, june()).await?.digest;
    office.rent(5_000, "2027-06-15", "2027-06-01").await?;
    for body in [
        json!({"month":"2027-06","digest":digest}),
        json!({"month":"junho","digest":digest}),
    ] {
        app.post(PAGE)
            .acting_as(&office.admin)
            .json(body)
            .await
            .assert_status(422);
    }
    assert!(!is_closed(&office).await?);
    Ok(())
}

/// The form of an entry sends the closed month that it corrects.
#[laravel::test]
async fn the_entry_form_books_a_correction(app: Application) -> laravel::Result<()> {
    let office = office(&app).await?;
    office.close_june().await?;
    let rent = crate::common::finance::category(office.firm.id, "aluguel").await?;
    let body = |day: &str, corrects: serde_json::Value| {
        json!({"account_id":office.bank,"category_id":rent,"amount_brl":"12,34","direction":"saida",
            "occurred_on":day,"competence_month":format!("{}-01", &day[..7]),"description":"Aluguel","corrects_month":corrects})
    };
    let path = "/erp/financeiro/lancamentos";
    let post = async |body| app.post(path).acting_as(&office.admin).json(body).await;
    post(body("2027-06-15", json!(null))).await.assert_status(422);
    post(body("2027-10-05", json!("2027-05-01"))).await.assert_status(422);
    post(body("2027-10-05", json!("2027-06-01"))).await.assert_redirect();
    let listed = finance::entries(office.firm.id).await?;
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].corrects_month.as_deref(), Some("2027-06-01"));
    Ok(())
}
