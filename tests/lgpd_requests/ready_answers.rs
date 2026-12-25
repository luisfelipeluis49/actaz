//! The ready answer of a deletion request says what the decision does, not what was not decided yet (#519).

use app::models::Contact;
use app::services::lgpd_requests;
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::Value;

use super::{LgpdFixture, setup_fixture};

fn page_props(body: &str) -> Value {
    let marker = "<script data-page=\"app\" type=\"application/json\">";
    let start = body.find(marker).expect("data-page script") + marker.len();
    let end = start + body[start..].find("</script>").expect("end of data-page script");
    serde_json::from_str::<Value>(&body[start..end]).expect("page json")["props"].take()
}

/// The request view of a new deletion request of a contact of this type.
async fn deletion_request(app: &Application, f: &LgpdFixture, contact_type: &str) -> laravel::Result<(i64, Value)> {
    let contact = create!(Contact::factory() {
        firm_id: f.firm_a.id,
        name: "Titular da Resposta",
        contact_type: contact_type,
    })
    .await?;
    let req = lgpd_requests::create_portal_request(f.firm_a.id, contact.id, "eliminacao").await?;
    Ok((req.id, request_view(app, f, req.id).await))
}

async fn request_view(app: &Application, f: &LgpdFixture, request_id: i64) -> Value {
    let page = app.get(format!("/adm/lgpd/{request_id}")).acting_as(&f.admin_a).await;
    page.assert_ok();
    page_props(&page.text())["request"].take()
}

fn template<'a>(view: &'a Value, decision: &str) -> &'a str {
    view["response_templates"][decision].as_str().unwrap_or_default()
}

#[laravel::test]
async fn the_answer_says_partial_when_records_must_be_kept(app: Application) -> laravel::Result<()> {
    let f = setup_fixture().await?;
    let (_, view) = deletion_request(&app, &f, "client").await?;

    for decision in ["atendida", "negada_parcial"] {
        let text = template(&view, decision);
        assert!(text.contains("permanecem conservados"), "{decision}: {text}");
        assert!(!text.contains("integralmente"), "{decision}: {text}");
    }
    assert!(template(&view, "negada").contains("não foi atendida"));
    assert_eq!(view["response_saved"], false);
    Ok(())
}

#[laravel::test]
async fn the_answer_says_complete_when_nothing_is_kept(app: Application) -> laravel::Result<()> {
    let f = setup_fixture().await?;
    let (_, view) = deletion_request(&app, &f, "lead").await?;

    for decision in ["atendida", "negada_parcial"] {
        assert!(
            template(&view, decision).contains("atendida integralmente"),
            "{decision}"
        );
    }
    Ok(())
}

#[laravel::test]
async fn a_refused_request_is_not_answered_as_an_erasure(app: Application) -> laravel::Result<()> {
    let f = setup_fixture().await?;
    let (request_id, view) = deletion_request(&app, &f, "client").await?;
    app.post(format!("/adm/lgpd/{request_id}/decisao-eliminacao"))
        .acting_as(&f.admin_a)
        .form([
            ("expected_revision", view["revision"].to_string()),
            ("status", "negada".to_string()),
            ("reason", "Processo em andamento".to_string()),
        ])
        .await
        .assert_redirect_to(format!("/adm/lgpd/{request_id}"));

    let decided = request_view(&app, &f, request_id).await;
    let answer = decided["response_text"].as_str().unwrap_or_default();
    assert!(
        answer.contains("não foi atendida") && answer.contains("Processo em andamento"),
        "{answer}"
    );
    assert!(!answer.contains("foram eliminados"), "{answer}");
    assert_eq!(decided["response_templates"], Value::Null);
    Ok(())
}

async fn send_answer(app: &Application, f: &LgpdFixture, request_id: i64, revision: &Value) -> TestResponse {
    app.post(format!("/adm/lgpd/{request_id}/resposta"))
        .acting_as(&f.admin_a)
        .form([
            ("expected_revision", revision.to_string()),
            ("response_text", "Seus dados foram eliminados.".to_string()),
        ])
        .await
}

#[laravel::test]
async fn an_answer_before_the_decision_leaves_the_deletion_request_open(app: Application) -> laravel::Result<()> {
    let f = setup_fixture().await?;
    let (request_id, view) = deletion_request(&app, &f, "client").await?;

    send_answer(&app, &f, request_id, &view["revision"])
        .await
        .assert_invalid(&["response_text"]);
    let open = request_view(&app, &f, request_id).await;
    assert_eq!(open["status"], "recebida");
    assert_eq!(open["revision"], view["revision"]);
    assert_eq!(open["response_saved"], false);
    assert_eq!(open["response_sent_at"], Value::Null);

    app.post(format!("/adm/lgpd/{request_id}/decisao-eliminacao"))
        .acting_as(&f.admin_a)
        .form([
            ("expected_revision", open["revision"].to_string()),
            ("status", "negada".to_string()),
            ("reason", "Processo em andamento".to_string()),
        ])
        .await
        .assert_redirect_to(format!("/adm/lgpd/{request_id}"));
    let decided = request_view(&app, &f, request_id).await;
    send_answer(&app, &f, request_id, &decided["revision"])
        .await
        .assert_redirect_to(format!("/adm/lgpd/{request_id}"));

    let answered = request_view(&app, &f, request_id).await;
    assert_eq!(answered["status"], "negada");
    assert_eq!(answered["response_text"], "Seus dados foram eliminados.");
    assert!(answered["response_sent_at"].is_i64());
    Ok(())
}
