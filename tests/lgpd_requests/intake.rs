use app::models::{Contact, DataSubjectRequest};
use app::services::lgpd_requests;
use laravel::db;
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;

use super::{LgpdFixture, portal_login, setup_fixture};

async fn register_staff_request(
    app: &Application,
    f: &LgpdFixture,
    contact: &Contact,
) -> laravel::Result<DataSubjectRequest> {
    // Collaborator without lgpd.gerir gets 403.
    app.get("/adm/lgpd").acting_as(&f.collaborator).await.assert_status(403);

    // Admin registers a request.
    let create_res = app
        .post("/adm/lgpd")
        .acting_as(&f.admin_a)
        .form([
            ("contact_id", contact.id.to_string()),
            ("request_type", "confirmacao".to_string()),
            ("channel", "manual".to_string()),
            ("received_on", "2026-12-01".to_string()),
            ("simplified_immediate", "1".to_string()),
        ])
        .await;
    create_res.assert_redirect();

    let req = DataSubjectRequest::query()
        .filter(DataSubjectRequest::firm_id.eq(f.firm_a.id))
        .first()
        .await?
        .expect("created request");
    assert_eq!(req.status, "identidade_pendente");
    assert_eq!(req.received_on.to_string(), "2026-12-01");
    assert_eq!(req.due_on.to_string(), "2026-12-16"); // 15 days per Art. 19 II
    assert!(req.simplified_replied_at.is_some());
    Ok(req)
}

async fn verify_identity_flow(
    app: &Application,
    f: &LgpdFixture,
    req: &DataSubjectRequest,
) -> laravel::Result<DataSubjectRequest> {
    // Cross-firm 404.
    app.get(format!("/adm/lgpd/{}", req.id))
        .acting_as(&f.admin_b)
        .await
        .assert_status(404);

    // Stale-tab guard (409) when expected_revision mismatches.
    app.post(format!("/adm/lgpd/{}/verificar-identidade", req.id))
        .acting_as(&f.admin_a)
        .form([("expected_revision", "999"), ("method", "RG conferido")])
        .await
        .assert_status(409);

    // Verify identity succeeds and advances status.
    app.post(format!("/adm/lgpd/{}/verificar-identidade", req.id))
        .acting_as(&f.admin_a)
        .form([
            ("expected_revision", req.revision.to_string()),
            ("method", "RG conferido por videochamada".to_string()),
        ])
        .await
        .assert_redirect();

    let req = DataSubjectRequest::find_or_fail(req.id).await?;
    assert_eq!(req.status, "recebida");
    assert!(req.identity_verified_at.is_some());
    Ok(req)
}

#[laravel::test]
async fn staff_lifecycle_due_date_permissions_cross_firm_and_stale_guard(app: Application) -> laravel::Result<()> {
    let f = setup_fixture().await?;
    let contact = create!(Contact::factory() {
        firm_id: f.firm_a.id,
        name: "Maria Silva",
        email: Some("maria@exemplo.com.br".to_string()),
    })
    .await?;

    let req = register_staff_request(&app, &f, &contact).await?;
    let req = verify_identity_flow(&app, &f, &req).await?;

    // Append-only history cannot be mutated.
    let err = db::query!("UPDATE data_subject_request_events SET event_type = 'tampered' WHERE request_id = {req.id}")
        .update()
        .await
        .unwrap_err();
    assert!(err.to_string().contains("append-only"));

    Ok(())
}

async fn assert_portal_requests_for_contact_a(
    app: &Application,
    f: &LgpdFixture,
    contact_a: &Contact,
    login_res: &TestResponse,
) -> laravel::Result<()> {
    // Portal page renders.
    app.get("/portal/meus-dados")
        .with_cookies_from(login_res)
        .await
        .assert_ok()
        .assert_header("cache-control", "private, no-store");

    // Disallowed type for portal (confirmacao) -> 422.
    app.post("/portal/meus-dados")
        .with_cookies_from(login_res)
        .form([("request_type", "confirmacao")])
        .await
        .assert_status(422);

    // Allowed type (acesso) creates request for contact_a in 'recebida' status.
    app.post("/portal/meus-dados")
        .with_cookies_from(login_res)
        .form([("request_type", "acesso")])
        .await
        .assert_redirect_to("/portal/meus-dados");

    let req_a = DataSubjectRequest::query()
        .filter(DataSubjectRequest::firm_id.eq(f.firm_a.id) & DataSubjectRequest::contact_id.eq(Some(contact_a.id)))
        .first()
        .await?
        .expect("portal request");
    assert_eq!(req_a.channel, "client_portal");
    assert_eq!(req_a.status, "recebida");
    Ok(())
}

#[laravel::test]
async fn portal_request_requires_session_and_isolates_contacts(app: Application) -> laravel::Result<()> {
    let f = setup_fixture().await?;
    let contact_a = create!(Contact::factory() {
        firm_id: f.firm_a.id,
        name: "Ana Portal",
        email: Some("ana-portal@exemplo.com.br".to_string()),
    })
    .await?;
    let contact_b = create!(Contact::factory() {
        firm_id: f.firm_a.id,
        name: "Outro Cliente",
        email: Some("outro-portal@exemplo.com.br".to_string()),
    })
    .await?;

    // Unauthenticated access redirects to /portal/entrar.
    app.get("/portal/meus-dados").await.assert_redirect_to("/portal/entrar");

    // Invite and log in contact_a.
    let login_res = portal_login(&app, &f, &contact_a, "ana-portal@exemplo.com.br").await?;
    assert_portal_requests_for_contact_a(&app, &f, &contact_a, &login_res).await?;

    // Create a portal request for contact_b and verify contact_a gets 404 when trying to download it.
    let req_b = lgpd_requests::create_portal_request(f.firm_a.id, contact_b.id, "portabilidade").await?;
    app.get(format!("/portal/meus-dados/{}/download", req_b.id))
        .with_cookies_from(&login_res)
        .await
        .assert_status(404);

    Ok(())
}

async fn dedupe_then_fill_hourly_quota(app: &Application, login_res: &TestResponse) {
    // Loop POST of the same type: 1st succeeds, 2nd returns 409 (duplicate open request).
    app.post("/portal/meus-dados")
        .with_cookies_from(login_res)
        .form([("request_type", "acesso")])
        .await
        .assert_redirect_to("/portal/meus-dados");
    app.post("/portal/meus-dados")
        .with_cookies_from(login_res)
        .form([("request_type", "acesso")])
        .await
        .assert_status(409);

    // Create 4 more requests of distinct types (total 5 in the last hour).
    for req_type in ["portabilidade", "correcao", "eliminacao", "revogacao_consentimento"] {
        app.post("/portal/meus-dados")
            .with_cookies_from(login_res)
            .form([("request_type", req_type)])
            .await
            .assert_redirect_to("/portal/meus-dados");
    }
}

async fn assert_hourly_cap_after_cancel(
    app: &Application,
    f: &LgpdFixture,
    contact: &Contact,
    login_res: &TestResponse,
) -> laravel::Result<()> {
    // Close the 'acesso' request so it's no longer open, then POST 'acesso' again -> hits 5/hour cap (429).
    let open_acesso = DataSubjectRequest::query()
        .filter(
            DataSubjectRequest::firm_id.eq(f.firm_a.id)
                & DataSubjectRequest::contact_id.eq(Some(contact.id))
                & DataSubjectRequest::request_type.eq("acesso"),
        )
        .first()
        .await?
        .expect("acesso request");
    lgpd_requests::update_status(
        f.firm_a.id,
        open_acesso.id,
        f.admin_a.id,
        open_acesso.revision,
        "cancelada",
        None,
    )
    .await?;

    app.post("/portal/meus-dados")
        .with_cookies_from(login_res)
        .form([("request_type", "acesso")])
        .await
        .assert_status(429);
    Ok(())
}

#[laravel::test]
async fn portal_intake_dedupes_open_requests_and_enforces_hourly_cap(app: Application) -> laravel::Result<()> {
    let f = setup_fixture().await?;
    let contact = create!(Contact::factory() {
        firm_id: f.firm_a.id,
        name: "Portal Cap",
        email: Some("portal-cap@exemplo.com.br".to_string()),
    })
    .await?;

    let login_res = portal_login(&app, &f, &contact, "portal-cap@exemplo.com.br").await?;
    dedupe_then_fill_hourly_quota(&app, &login_res).await;
    assert_hourly_cap_after_cancel(&app, &f, &contact, &login_res).await?;

    Ok(())
}
