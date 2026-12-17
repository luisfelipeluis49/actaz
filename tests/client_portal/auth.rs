use app::mail::PortalLoginCodeMail;
use app::models::{Contact, LegalCase, PortalLoginToken};
use laravel::mail;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;

use super::setup_fixture;

#[laravel::test]
async fn auth_enumeration_single_use_expiry_rate_limit_and_timeouts(app: Application) -> laravel::Result<()> {
    let (_firm_a, admin_a, collaborator, _firm_b, _admin_b, contact, _case) = setup_fixture().await?;
    let mail = mail::fake();

    // Collaborator lacks portal.gerir -> 403
    app.post(format!("/erp/crm/contacts/{}/portal/convite", contact.id))
        .acting_as(&collaborator)
        .await
        .assert_status(403);

    // Admin invites contact
    app.post(format!("/erp/crm/contacts/{}/portal/convite", contact.id))
        .acting_as(&admin_a)
        .await
        .assert_redirect();

    // Unknown email returns exact same generic redirect + status (no enumeration)
    let unknown_resp = app
        .post("/portal/entrar")
        .form([("email", "naoexiste@cliente.com.br")])
        .await;
    unknown_resp.assert_redirect_to("/portal/codigo");
    mail.assert_nothing_sent();

    // Invited email returns same redirect and sends magic link + OTP
    let known_resp = app.post("/portal/entrar").form([("email", "ana@cliente.com.br")]).await;
    known_resp.assert_redirect_to("/portal/codigo");
    mail.assert_sent::<PortalLoginCodeMail>();

    let sent = mail.sent::<PortalLoginCodeMail>();
    assert_eq!(sent.len(), 1);
    let otp = sent[0].mailable().otp_code.clone();
    let magic_url = sent[0].mailable().magic_url.clone();
    let magic_token = magic_url.split("token=").nth(1).expect("token").to_string();

    // Tokens/codes are stored ONLY as hashes, never plaintext
    let stored_token = PortalLoginToken::query()
        .filter(PortalLoginToken::contact_id.eq(contact.id))
        .first()
        .await?
        .expect("token row");
    assert_ne!(stored_token.magic_token_hash, magic_token);
    assert_ne!(stored_token.otp_code_hash, otp);

    // Wrong OTP fails, and 5 wrong attempts lock out the token
    for _ in 0..5 {
        app.post("/portal/codigo")
            .form([("email", "ana@cliente.com.br"), ("code", "999999")])
            .await
            .assert_invalid(&["code"]);
    }
    // Even the right OTP fails once locked out
    app.post("/portal/codigo")
        .form([("email", "ana@cliente.com.br"), ("code", otp.as_str())])
        .await
        .assert_invalid(&["code"]);

    // Request a fresh login within 60s cooldown -> blocked silently with identical redirect
    app.post("/portal/entrar")
        .form([("email", "ana@cliente.com.br")])
        .await
        .assert_redirect_to("/portal/codigo");
    assert_eq!(mail.sent::<PortalLoginCodeMail>().len(), 1);

    // After 61s cooldown, a fresh login succeeds
    app.travel(61.seconds());
    app.post("/portal/entrar")
        .form([("email", "ana@cliente.com.br")])
        .await
        .assert_redirect_to("/portal/codigo");
    let sent = mail.sent::<PortalLoginCodeMail>();
    assert_eq!(sent.len(), 2);
    let fresh_magic = sent[1]
        .mailable()
        .magic_url
        .split("token=")
        .nth(1)
        .expect("token")
        .to_string();

    let login_res = app.get(format!("/portal/magic?token={fresh_magic}")).await;
    login_res.assert_redirect_to("/portal");
    login_res.assert_header("cache-control", "private, no-store");
    login_res.assert_header("x-robots-tag", "noindex, nofollow");

    // Reusing the same magic link fails
    app.get(format!("/portal/magic?token={fresh_magic}"))
        .await
        .assert_redirect_to("/portal/entrar");

    // Portal session works on /portal
    let portal_res = app.get("/portal").with_cookies_from(&login_res).await;
    portal_res.assert_ok();
    portal_res.assert_header("cache-control", "private, no-store");

    // Idle timeout after 31 minutes revokes access
    app.travel(31.minutes());
    app.get("/portal")
        .with_cookies_from(&login_res)
        .await
        .assert_redirect_to("/portal/entrar");

    Ok(())
}

#[laravel::test]
async fn tenant_client_and_realm_isolation_enforced(app: Application) -> laravel::Result<()> {
    let (firm_a, admin_a, _collab, firm_b, admin_b, contact_a, case_a) = setup_fixture().await?;
    let mail = mail::fake();

    let contact_b = create!(Contact::factory() {
        firm_id: firm_a.id,
        name: "Bruno Outro Cliente",
        email: Some("bruno@cliente.com.br".to_string()),
    })
    .await?;
    let mut case_b = create!(LegalCase::factory() {
        firm_id: firm_a.id,
        contact_id: Some(contact_b.id),
        title: "Processo Confidencial do Bruno",
    })
    .await?;
    laravel::model::update!(case_b { portal_enabled: true }).await?;

    // Invite & enable case_a for contact_a
    app.post(format!("/erp/crm/contacts/{}/portal/convite", contact_a.id))
        .acting_as(&admin_a)
        .await
        .assert_redirect();
    app.put(format!("/erp/juridico/cases/{}/portal", case_a.id))
        .acting_as(&admin_a)
        .form([("portal_enabled", "1"), ("portal_status_summary", "Tudo certo.")])
        .await
        .assert_redirect();

    // ERP session cannot access /portal (redirects to /portal/entrar)
    app.get("/portal")
        .acting_as(&admin_a)
        .await
        .assert_redirect_to("/portal/entrar");

    // Cross-firm login attempt (contact_a on firm_b host) sends nothing
    app.post("/portal/entrar")
        .header("host", "firm-b.test")
        .form([("email", "ana@cliente.com.br")])
        .await
        .assert_redirect_to("/portal/codigo");
    mail.assert_nothing_sent();

    // Log in contact_a on firm_a
    app.post("/portal/entrar")
        .form([("email", "ana@cliente.com.br")])
        .await
        .assert_redirect();
    let otp = mail.sent::<PortalLoginCodeMail>()[0].mailable().otp_code.clone();
    let login_res = app
        .post("/portal/codigo")
        .form([("email", "ana@cliente.com.br"), ("code", otp.as_str())])
        .await;
    login_res.assert_redirect_to("/portal");

    // Portal session cannot access ERP routes (redirects to /login)
    app.get("/erp")
        .with_cookies_from(&login_res)
        .await
        .assert_redirect_to("/login");

    // Contact A can see case_a, but gets 404 for contact_b's case_b
    app.get(format!("/portal/processos/{}", case_a.id))
        .with_cookies_from(&login_res)
        .await
        .assert_ok();
    app.get(format!("/portal/processos/{}", case_b.id))
        .with_cookies_from(&login_res)
        .await
        .assert_status(404);

    // Firm B admin cannot manage Firm A's contact or case (404)
    app.post(format!("/erp/crm/contacts/{}/portal/convite", contact_a.id))
        .acting_as(&admin_b)
        .await
        .assert_status(404);
    let _ = firm_b;

    // Logout everywhere revokes session and clears cookie with matching Path=/portal
    let logout_res = app.post("/portal/sair-de-todos").with_cookies_from(&login_res).await;
    logout_res.assert_redirect_to("/portal/entrar");
    let set_cookies: Vec<String> = logout_res
        .headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|v| v.to_str().ok().map(str::to_owned))
        .collect();
    assert!(
        set_cookies
            .iter()
            .any(|c| c.contains("actaz_portal_session=") && c.contains("Path=/portal") && c.contains("Max-Age=0")),
        "expected expired portal cookie with Path=/portal, got: {set_cookies:?}"
    );
    app.get("/portal")
        .with_cookies_from(&login_res)
        .await
        .assert_redirect_to("/portal/entrar");

    Ok(())
}
