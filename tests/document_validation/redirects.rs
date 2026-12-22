use super::{ScriptedProvider, app_with_gemini, minimal_pdf, setup_fixture, store_case_pdf};
use app::models::{DocumentRequirement, User};
use app::services::agent_runtime::RuntimeLlmOverride;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::json;
use std::sync::Arc;

fn multipart_pdf(boundary: &str, filename: &str) -> Vec<u8> {
    let mut body = Vec::new();
    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(
        format!("Content-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\n").as_bytes(),
    );
    body.extend_from_slice(b"Content-Type: application/pdf\r\n\r\n");
    body.extend_from_slice(&minimal_pdf());
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    body
}

async fn follow_case_redirect(app: &Application, response: &TestResponse, user: &User, case_id: i64) -> TestResponse {
    response.assert_redirect();
    let expected = format!("/erp/juridico/cases/{case_id}");
    let location = response.header("location").expect("redirect location").to_owned();
    assert_eq!(location, expected);
    let page = app.get(&location).acting_as(user).await;
    page.assert_ok();
    page
}

#[laravel::test(app = app_with_gemini)]
async fn all_seven_actions_redirect_to_case_page_and_return_200(app: Application) -> laravel::Result<()> {
    let (firm_a, admin_a, _collab, _firm_b, _admin_b, contact, legal_case) = setup_fixture(true).await?;
    let provider = Arc::new(ScriptedProvider::default());
    app.swap(RuntimeLlmOverride(Some(provider)));
    let case_id = legal_case.id;

    let res = app
        .post(format!("/erp/juridico/processos/{case_id}/documentos-exigidos"))
        .json(json!({
            "label": "Comprovante",
            "expected_kind": "comprovante_residencia",
            "max_age_days": 90,
            "contact_id": contact.id,
        }))
        .acting_as(&admin_a)
        .await;
    follow_case_redirect(&app, &res, &admin_a, case_id).await;

    let req = DocumentRequirement::query()
        .filter(DocumentRequirement::firm_id.eq(firm_a.id) & DocumentRequirement::legal_case_id.eq(case_id))
        .first()
        .await?
        .expect("created requirement");

    assert_update_upload_attach_redirects(&app, &admin_a, firm_a.id, case_id, contact.id, req.id).await?;
    assert_validate_decide_destroy_redirects(&app, &admin_a, case_id, req.id).await;
    Ok(())
}

async fn assert_update_upload_attach_redirects(
    app: &Application,
    admin: &User,
    firm_id: i64,
    case_id: i64,
    contact_id: i64,
    req_id: i64,
) -> laravel::Result<()> {
    let base = format!("/erp/juridico/processos/{case_id}/documentos-exigidos/{req_id}");
    let res = app
        .put(&base)
        .json(json!({
            "label": "Comprovante atualizado",
            "expected_kind": "comprovante_residencia",
            "max_age_days": 60,
            "contact_id": contact_id,
        }))
        .acting_as(admin)
        .await;
    follow_case_redirect(app, &res, admin, case_id).await;

    let boundary = "----actaz-doc-req-redirect";
    let res = app
        .post(format!("{base}/upload"))
        .header("content-type", format!("multipart/form-data; boundary={boundary}"))
        .body(multipart_pdf(boundary, "comprovante.pdf"))
        .acting_as(admin)
        .await;
    follow_case_redirect(app, &res, admin, case_id).await;

    let doc = store_case_pdf(firm_id, case_id, contact_id, admin.id, "Anexo").await?;
    let res = app
        .post(format!("{base}/vincular"))
        .json(json!({ "vault_document_id": doc.id }))
        .acting_as(admin)
        .await;
    follow_case_redirect(app, &res, admin, case_id).await;
    Ok(())
}

async fn assert_validate_decide_destroy_redirects(app: &Application, admin: &User, case_id: i64, req_id: i64) {
    let res = app
        .post(format!(
            "/erp/juridico/processos/{case_id}/documentos-exigidos/{req_id}/validar"
        ))
        .acting_as(admin)
        .await;
    follow_case_redirect(app, &res, admin, case_id).await;

    let res = app
        .post(format!(
            "/erp/juridico/processos/{case_id}/documentos-exigidos/{req_id}/decisao"
        ))
        .json(json!({ "status": "validado", "notes": "OK" }))
        .acting_as(admin)
        .await;
    follow_case_redirect(app, &res, admin, case_id).await;

    let res = app
        .delete(format!(
            "/erp/juridico/processos/{case_id}/documentos-exigidos/{req_id}"
        ))
        .acting_as(admin)
        .await;
    follow_case_redirect(app, &res, admin, case_id).await;
}

#[laravel::test(app = app_with_gemini)]
async fn requirement_activities_appear_in_case_history(app: Application) -> laravel::Result<()> {
    let (firm_a, admin_a, _collab, _firm_b, _admin_b, contact, legal_case) = setup_fixture(false).await?;
    let case_id = legal_case.id;

    app.post(format!("/erp/juridico/processos/{case_id}/documentos-exigidos"))
        .json(json!({
            "label": "Procuração",
            "expected_kind": "procuracao",
            "max_age_days": null,
            "contact_id": contact.id,
        }))
        .acting_as(&admin_a)
        .await
        .assert_redirect();

    let req = DocumentRequirement::query()
        .filter(DocumentRequirement::firm_id.eq(firm_a.id) & DocumentRequirement::legal_case_id.eq(case_id))
        .first()
        .await?
        .expect("created requirement");

    for (status, notes) in [
        ("validado", "Aprovado na conferência"),
        ("recusado", "Falta assinatura"),
    ] {
        app.post(format!(
            "/erp/juridico/processos/{case_id}/documentos-exigidos/{}/decisao",
            req.id
        ))
        .json(json!({ "status": status, "notes": notes }))
        .acting_as(&admin_a)
        .await
        .assert_redirect();
    }

    assert_case_page_plain_fields_and_history(&app, &admin_a, case_id, req.id).await;
    Ok(())
}

async fn assert_case_page_plain_fields_and_history(app: &Application, admin: &User, case_id: i64, req_id: i64) {
    let page = app.get(format!("/erp/juridico/cases/{case_id}")).acting_as(admin).await;
    let inertia = page.assert_ok().assert_inertia();

    let reqs = inertia
        .prop("document_requirements")
        .and_then(|v| v.as_array())
        .expect("document_requirements array");
    let item = reqs.iter().find(|r| r["id"] == req_id).expect("requirement in dossier");
    assert_eq!(item["label"].as_str(), Some("Procuração"));
    assert_eq!(item["review_notes"].as_str(), Some("Falta assinatura"));

    let actions: Vec<&str> = inertia
        .prop("activity")
        .and_then(|v| v.as_array())
        .expect("activity array")
        .iter()
        .filter_map(|row| row["action"].as_str())
        .collect();
    assert!(actions.contains(&"document_requirement.created"), "actions={actions:?}");
    assert!(
        actions.contains(&"document_requirement.validated"),
        "actions={actions:?}"
    );
    assert!(
        actions.contains(&"document_requirement.rejected"),
        "actions={actions:?}"
    );
}
