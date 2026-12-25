//! A deletion request can be answered before it is decided, and a firm with one responsible person can decide it (#519,
//! ADR 0063).

use app::models::{Contact, DataSubjectRequest};
use app::services::lgpd_requests;
use laravel::db;
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

use super::{LgpdFixture, portal_login, setup_fixture};

const REASON: &str = "Sou o único advogado do escritório.";

/// Registered by `admin_a`, with the identity confirmed.
async fn staff_request(f: &LgpdFixture) -> laravel::Result<DataSubjectRequest> {
    let contact = create!(Contact::factory() { firm_id: f.firm_a.id, contact_type: "client" }).await?;
    let (firm_id, admin_id) = (f.firm_a.id, f.admin_a.id);
    let req =
        lgpd_requests::create_staff_request(firm_id, contact.id, "eliminacao", "manual", None, false, admin_id).await?;
    lgpd_requests::verify_identity(firm_id, req.id, admin_id, req.revision, "E-mail").await
}

async fn leave_one_responsible_person(f: &LgpdFixture) -> laravel::Result<()> {
    db::query!("UPDATE firm_user SET active = false WHERE firm_id = {f.firm_a.id} AND user_id = {f.admin_a2.id}")
        .update()
        .await?;
    Ok(())
}

async fn decide(app: &Application, f: &LgpdFixture, req: &DataSubjectRequest, alone: Option<&str>) -> TestResponse {
    decide_as(app, f, req, "negada", alone).await
}

async fn decide_as(
    app: &Application,
    f: &LgpdFixture,
    req: &DataSubjectRequest,
    status: &str,
    alone: Option<&str>,
) -> TestResponse {
    let mut form = vec![
        ("expected_revision", req.revision.to_string()),
        ("status", status.to_string()),
        ("reason", "Processo em andamento".to_string()),
    ];
    form.extend(alone.map(|reason| ("alone_reason", reason.to_string())));
    app.post(format!("/adm/lgpd/{}/decisao-eliminacao", req.id))
        .acting_as(&f.admin_a)
        .form(form)
        .await
}

async fn answer_interim(app: &Application, f: &LgpdFixture, req: &DataSubjectRequest, text: &str) -> TestResponse {
    app.post(format!("/adm/lgpd/{}/resposta-provisoria", req.id))
        .acting_as(&f.admin_a)
        .form([
            ("expected_revision", req.revision.to_string()),
            ("interim_text", text.to_string()),
        ])
        .await
}

async fn page(app: &Application, f: &LgpdFixture, id: i64) -> Value {
    let page = app.get(format!("/adm/lgpd/{id}")).acting_as(&f.admin_a).await;
    page.assert_ok()
        .assert_inertia()
        .prop("request")
        .expect("request")
        .clone()
}

/// The request as the list shows it.
async fn listed(app: &Application, f: &LgpdFixture, id: i64) -> Value {
    let page = app.get("/adm/lgpd").acting_as(&f.admin_a).await;
    let page = page.assert_ok().assert_inertia();
    let rows = page.prop("requests").and_then(Value::as_array).expect("requests");
    rows.iter()
        .find(|row| row["id"] == json!(id))
        .expect("the request")
        .clone()
}

#[laravel::test]
async fn an_interim_answer_goes_out_and_the_request_stays_open(app: Application) -> laravel::Result<()> {
    let f = setup_fixture().await?;
    let req = staff_request(&f).await?;
    let ready = page(&app, &f, req.id).await["interim_template"].clone();
    assert!(ready.as_str().expect("a ready text").contains("nada foi eliminado"));

    answer_interim(&app, &f, &req, "  ")
        .await
        .assert_invalid(&["interim_text"]);
    answer_interim(&app, &f, &req, "Recebemos o pedido.")
        .await
        .assert_redirect_to(format!("/adm/lgpd/{}", req.id));

    let view = page(&app, &f, req.id).await;
    assert_eq!(view["status"], json!(req.status));
    assert_eq!(view["interim_text"], "Recebemos o pedido.");
    assert!(view["interim_sent_at"].is_i64());
    assert_eq!(view["response_sent_at"], Value::Null);
    let stored = DataSubjectRequest::find_or_fail(req.id).await?;
    assert_eq!(stored.revision, req.revision + 1);
    // The page was opened before the first answer.
    answer_interim(&app, &f, &req, "De novo").await.assert_status(409);
    Ok(())
}

#[laravel::test]
async fn a_decided_request_takes_no_interim_answer(app: Application) -> laravel::Result<()> {
    let f = setup_fixture().await?;
    let req = staff_request(&f).await?;
    leave_one_responsible_person(&f).await?;
    decide(&app, &f, &req, Some(REASON)).await.assert_redirect();

    let decided = DataSubjectRequest::find_or_fail(req.id).await?;
    answer_interim(&app, &f, &decided, "Recebemos o pedido.")
        .await
        .assert_invalid(&["interim_text"]);
    Ok(())
}

#[laravel::test]
async fn the_person_reads_the_interim_answer_in_the_portal(app: Application) -> laravel::Result<()> {
    let f = setup_fixture().await?;
    let contact = create!(Contact::factory() {
        firm_id: f.firm_a.id,
        email: Some("titular@exemplo.com.br".to_string()),
    })
    .await?;
    let req = lgpd_requests::create_portal_request(f.firm_a.id, contact.id, "eliminacao").await?;
    answer_interim(&app, &f, &req, "Seu pedido está em análise.")
        .await
        .assert_redirect();

    let login = portal_login(&app, &f, &contact, "titular@exemplo.com.br").await?;
    app.get("/portal/meus-dados")
        .with_cookies_from(&login)
        .await
        .assert_ok()
        .assert_see("Seu pedido está em análise.");
    Ok(())
}

#[laravel::test]
async fn a_second_responsible_person_keeps_the_rule_of_two(app: Application) -> laravel::Result<()> {
    let f = setup_fixture().await?;
    let req = staff_request(&f).await?;
    assert_eq!(page(&app, &f, req.id).await["can_decide_deletion"], false);
    decide(&app, &f, &req, Some(REASON)).await.assert_status(403);
    Ok(())
}

#[laravel::test]
async fn the_only_responsible_person_decides_with_a_reason(app: Application) -> laravel::Result<()> {
    let f = setup_fixture().await?;
    let req = staff_request(&f).await?;
    leave_one_responsible_person(&f).await?;
    assert_eq!(page(&app, &f, req.id).await["decides_alone"], true);

    for missing in [None, Some("curto")] {
        decide(&app, &f, &req, missing).await.assert_invalid(&["alone_reason"]);
    }
    assert_eq!(DataSubjectRequest::find_or_fail(req.id).await?.status, req.status);
    decide(&app, &f, &req, Some(REASON)).await.assert_redirect();

    assert_eq!(DataSubjectRequest::find_or_fail(req.id).await?.status, "negada");
    app.assert_database_has(
        "activity_log",
        json!({ "action": "lgpd.request.decided_alone", "subject_id": req.id, "user_id": f.admin_a.id }),
    )
    .await;
    let event = db::query!(
        "SELECT summary_encrypted FROM data_subject_request_events
         WHERE request_id = {req.id} AND event_type = 'decided_alone'"
    )
    .scalar::<laravel::crypt::Encrypted<String>>()
    .await?;
    assert_eq!(event.expect("event").as_str(), REASON);
    Ok(())
}

/// The erasure cannot be undone, so the reason comes first.
#[laravel::test]
async fn nothing_is_erased_before_the_reason_is_there(app: Application) -> laravel::Result<()> {
    let f = setup_fixture().await?;
    leave_one_responsible_person(&f).await?;
    let lead = create!(Contact::factory() { firm_id: f.firm_a.id, contact_type: "lead" }).await?;
    let (firm_id, admin_id) = (f.firm_a.id, f.admin_a.id);
    let req =
        lgpd_requests::create_staff_request(firm_id, lead.id, "eliminacao", "manual", None, false, admin_id).await?;
    let req = lgpd_requests::verify_identity(firm_id, req.id, admin_id, req.revision, "E-mail").await?;

    decide_as(&app, &f, &req, "atendida", None)
        .await
        .assert_invalid(&["alone_reason"]);
    assert!(Contact::find(lead.id).await?.is_some());
    assert_eq!(DataSubjectRequest::find_or_fail(req.id).await?.revision, req.revision);

    decide_as(&app, &f, &req, "atendida", Some(REASON))
        .await
        .assert_redirect();
    assert!(Contact::find(lead.id).await?.is_none());
    Ok(())
}

#[laravel::test]
async fn a_decided_request_is_open_and_overdue_until_it_is_answered(app: Application) -> laravel::Result<()> {
    let f = setup_fixture().await?;
    let req = staff_request(&f).await?;
    leave_one_responsible_person(&f).await?;
    decide(&app, &f, &req, Some(REASON)).await.assert_redirect();
    db::query!("UPDATE data_subject_requests SET due_on = '2026-01-15' WHERE id = {req.id}")
        .update()
        .await?;

    let row = listed(&app, &f, req.id).await;
    assert_eq!(
        (&row["awaits_answer"], &row["is_overdue"]),
        (&json!(true), &json!(true))
    );
    assert_eq!(page(&app, &f, req.id).await["awaits_answer"], true);

    let decided = DataSubjectRequest::find_or_fail(req.id).await?;
    app.post(format!("/adm/lgpd/{}/resposta", req.id))
        .acting_as(&f.admin_a)
        .form([
            ("expected_revision", decided.revision.to_string()),
            ("response_text", "Seu pedido foi recusado.".to_string()),
        ])
        .await
        .assert_redirect();
    let row = listed(&app, &f, req.id).await;
    assert_eq!(
        (&row["awaits_answer"], &row["is_overdue"]),
        (&json!(false), &json!(false))
    );
    Ok(())
}
