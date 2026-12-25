use app::mail::OutboxPlainMail;
use app::models::{Contact, LegalCase, PortalLoginToken, User};
use laravel::mail;
use laravel::mail::MailFake;
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;

use super::{deliver_outbox, extract_magic_token_from_body, extract_otp_from_body, invite_contact, setup_fixture};

/// Unknown e-mails get the same redirect as known ones, and no mail goes out.
async fn assert_unknown_email_is_silent(app: &Application, mail: &MailFake) {
    // Unknown email returns exact same generic redirect + status (no enumeration)
    let unknown_resp = app
        .post("/portal/entrar")
        .form([("email", "naoexiste@cliente.com.br")])
        .await;
    unknown_resp.assert_redirect_to("/portal/codigo");
    deliver_outbox().await.expect("deliver outbox");
    mail.assert_nothing_sent();
}

/// Requests a code for the invited client and returns the OTP and magic-link token that were mailed.
async fn send_known_login_code(app: &Application, mail: &MailFake) -> (String, String) {
    // Invited email returns same redirect and sends magic link + OTP via outbox
    let known_resp = app.post("/portal/entrar").form([("email", "ana@cliente.com.br")]).await;
    known_resp.assert_redirect_to("/portal/codigo");
    deliver_outbox().await.expect("deliver outbox");
    mail.assert_sent::<OutboxPlainMail>();

    let sent = mail.sent::<OutboxPlainMail>();
    assert_eq!(sent.len(), 1);
    let body = &sent[0].mailable().body;
    let otp = extract_otp_from_body(body);
    let magic_token = extract_magic_token_from_body(body);
    (otp, magic_token)
}

/// Tokens and codes are stored ONLY as hashes, never plaintext.
async fn assert_tokens_stored_hashed(contact_id: i64, magic_token: &str, otp: &str) -> laravel::Result<()> {
    let stored_token = PortalLoginToken::query()
        .filter(PortalLoginToken::contact_id.eq(contact_id))
        .first()
        .await?
        .expect("token row");
    assert_ne!(stored_token.magic_token_hash, magic_token);
    assert_ne!(stored_token.otp_code_hash, otp);
    Ok(())
}

/// Wrong OTP fails, and 5 wrong attempts lock out the token, so the right OTP fails too.
async fn assert_wrong_codes_lock_out(app: &Application, otp: &str) {
    // Wrong OTP fails, and 5 wrong attempts lock out the token
    for _ in 0..5 {
        app.post("/portal/codigo")
            .form([("email", "ana@cliente.com.br"), ("code", "999999")])
            .await
            .assert_invalid(&["code"]);
    }
    // Even the right OTP fails once locked out
    app.post("/portal/codigo")
        .form([("email", "ana@cliente.com.br"), ("code", otp)])
        .await
        .assert_invalid(&["code"]);
}

/// A request inside the 60s cooldown is silently ignored; after 61s a fresh login mails a new token.
async fn request_login_after_cooldown(app: &Application, mail: &MailFake) -> String {
    // Request a fresh login within 60s cooldown -> blocked silently with identical redirect
    app.post("/portal/entrar")
        .form([("email", "ana@cliente.com.br")])
        .await
        .assert_redirect_to("/portal/codigo");
    deliver_outbox().await.expect("deliver outbox");
    assert_eq!(mail.sent::<OutboxPlainMail>().len(), 1);

    // After 61s cooldown, a fresh login succeeds
    app.travel(61.seconds());
    app.post("/portal/entrar")
        .form([("email", "ana@cliente.com.br")])
        .await
        .assert_redirect_to("/portal/codigo");
    deliver_outbox().await.expect("deliver outbox");
    let sent = mail.sent::<OutboxPlainMail>();
    assert_eq!(sent.len(), 2);
    extract_magic_token_from_body(&sent[1].mailable().body)
}

/// GET renders the scanner-safe confirm page; POST consumes the magic link once.
async fn assert_magic_link_logs_in_once(app: &Application, fresh_magic: &str) -> TestResponse {
    let confirm_res = app.get(format!("/portal/magic?token={fresh_magic}")).await;
    confirm_res.assert_ok();
    confirm_res.assert_header("cache-control", "private, no-store");
    confirm_res.assert_header("referrer-policy", "no-referrer");

    let login_res = app.post("/portal/magic").form([("token", fresh_magic)]).await;
    login_res.assert_redirect_to("/portal");
    login_res.assert_header("cache-control", "private, no-store");
    login_res.assert_header("x-robots-tag", "noindex, nofollow");

    // Reusing the same magic link fails
    app.post("/portal/magic")
        .form([("token", fresh_magic)])
        .await
        .assert_redirect_to("/portal/entrar");
    login_res
}

/// Creates a second client in `firm_id` with a portal-enabled case of their own.
async fn create_second_client_case(firm_id: i64) -> laravel::Result<LegalCase> {
    let contact_b = create!(Contact::factory() {
        firm_id: firm_id,
        name: "Bruno Outro Cliente",
        email: Some("bruno@cliente.com.br".to_string()),
    })
    .await?;
    let mut case_b = create!(LegalCase::factory() {
        firm_id: firm_id,
        contact_id: Some(contact_b.id),
        title: "Processo Confidencial do Bruno",
    })
    .await?;
    laravel::model::update!(case_b { portal_enabled: true }).await?;
    Ok(case_b)
}

/// A login attempt on another firm's host sends nothing.
async fn assert_cross_firm_login_sends_nothing(app: &Application, mail: &MailFake) {
    app.post("/portal/entrar")
        .header("host", "firm-b.test")
        .form([("email", "ana@cliente.com.br")])
        .await
        .assert_redirect_to("/portal/codigo");
    mail.assert_nothing_sent();
}

/// The portal session cannot reach ERP routes, and only sees its own client's cases.
async fn assert_portal_isolation(app: &Application, login_res: &TestResponse, case_a_id: i64, case_b_id: i64) {
    // Portal session cannot access ERP routes (redirects to /login)
    app.get("/erp")
        .with_cookies_from(login_res)
        .await
        .assert_redirect_to("/login");

    // Contact A can see case_a, but gets 404 for contact_b's case_b
    app.get(format!("/portal/processos/{case_a_id}"))
        .with_cookies_from(login_res)
        .await
        .assert_ok();
    app.get(format!("/portal/processos/{case_b_id}"))
        .with_cookies_from(login_res)
        .await
        .assert_status(404);
}

/// Firm B's administrator cannot manage Firm A's contact.
async fn assert_firm_b_cannot_manage(app: &Application, admin_b: &User, contact_id: i64) {
    // Firm B admin cannot manage Firm A's contact or case (404)
    app.post(format!("/erp/crm/contacts/{contact_id}/portal/convite"))
        .acting_as(admin_b)
        .await
        .assert_status(404);
}

/// Logout everywhere revokes the session and clears the cookie with matching Path=/portal.
async fn assert_logout_everywhere(app: &Application, login_res: &TestResponse) {
    let logout_res = app.post("/portal/sair-de-todos").with_cookies_from(login_res).await;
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
        .with_cookies_from(login_res)
        .await
        .assert_redirect_to("/portal/entrar");
}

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
    invite_contact(&app, &admin_a, &contact).await;
    assert_unknown_email_is_silent(&app, &mail).await;

    let (otp, magic_token) = send_known_login_code(&app, &mail).await;
    assert_tokens_stored_hashed(contact.id, &magic_token, &otp).await?;
    assert_wrong_codes_lock_out(&app, &otp).await;

    let fresh_magic = request_login_after_cooldown(&app, &mail).await;
    let login_res = assert_magic_link_logs_in_once(&app, &fresh_magic).await;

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
    let (firm_a, admin_a, _collab, _firm_b, admin_b, contact_a, case_a) = setup_fixture().await?;
    let mail = mail::fake();
    let case_b = create_second_client_case(firm_a.id).await?;

    // Invite & enable case_a for contact_a
    invite_contact(&app, &admin_a, &contact_a).await;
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

    assert_cross_firm_login_sends_nothing(&app, &mail).await;

    // Log in contact_a on firm_a
    app.post("/portal/entrar")
        .form([("email", "ana@cliente.com.br")])
        .await
        .assert_redirect();
    deliver_outbox().await?;
    let otp = extract_otp_from_body(&mail.sent::<OutboxPlainMail>()[0].mailable().body);
    let login_res = app
        .post("/portal/codigo")
        .form([("email", "ana@cliente.com.br"), ("code", otp.as_str())])
        .await;
    login_res.assert_redirect_to("/portal");

    assert_portal_isolation(&app, &login_res, case_a.id, case_b.id).await;
    assert_firm_b_cannot_manage(&app, &admin_b, contact_a.id).await;
    assert_logout_everywhere(&app, &login_res).await;

    Ok(())
}

fn with_an_https_address() -> laravel::Application {
    app::testing::configure()
        .with_env("APP_URL", "https://erp.actaz.test")
        .create()
}

/// The request arrives over plain HTTP with a port of the sender's choice (#486).
#[laravel::test(app = with_an_https_address)]
async fn the_access_link_leads_to_the_domain_of_the_firm(app: Application) -> laravel::Result<()> {
    let (mut firm, admin, _collaborator, _firm_b, _admin_b, contact, _case) = setup_fixture().await?;
    let mail = mail::fake();
    invite_contact(&app, &admin, &contact).await;
    laravel::model::update!(firm {
        domain: Some("silvasouza.example.test".to_owned())
    })
    .await?;
    app.post("http://silvasouza.example.test:9999/portal/entrar")
        .form([("email", contact.email.as_deref().unwrap_or_default())])
        .await;
    deliver_outbox().await?;
    let body = &mail
        .sent::<OutboxPlainMail>()
        .last()
        .expect("login mail")
        .mailable()
        .body
        .clone();
    assert!(
        body.contains("https://silvasouza.example.test/portal/magic?token="),
        "{body}"
    );
    Ok(())
}
