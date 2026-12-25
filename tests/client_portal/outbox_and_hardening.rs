use app::jobs::DeliverMailOutbox;
use app::mail::OutboxPlainMail;
use app::models::{DocumentRequirement, Firm, LegalCase, PortalLoginToken};
use app::services::mail_outbox::{CATEGORY_PORTAL_DOCUMENT_REQUEST, CATEGORY_PORTAL_LOGIN};
use app::services::portal::{self, RequestNotice};
use laravel::db;
use laravel::mail::{self, MailFake};
use laravel::model::{create, update};
use laravel::queue;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;

use super::{
    deliver_outbox, extract_magic_token_from_body, extract_otp_from_body, invite_contact, login_mail_bodies,
    setup_fixture,
};

async fn outbox_row(firm_id: i64, category: &str) -> laravel::Result<(String, String, String, String)> {
    let row = db::query!(
        "SELECT status, recipient_email_encrypted, subject_encrypted, body_encrypted
         FROM mail_outbox
         WHERE firm_id = {firm_id} AND category = {category}
         ORDER BY id DESC LIMIT 1"
    )
    .select_as::<(String, String, String, String)>()
    .await?
    .pop()
    .expect("outbox row");
    Ok(row)
}

async fn assert_login_outbox_encrypted(firm_id: i64, fake_mail: &MailFake) -> laravel::Result<()> {
    let (status, raw_email, raw_subject, raw_body) = outbox_row(firm_id, CATEGORY_PORTAL_LOGIN).await?;
    assert_eq!(status, "pending");
    assert!(!raw_email.contains("ana@cliente.com.br"));
    assert!(!raw_subject.contains("Portal do Cliente"));
    assert!(!raw_body.contains("/portal/magic?token="));

    deliver_outbox().await?;
    let delivered = login_mail_bodies(fake_mail);
    assert_eq!(delivered.len(), 1);
    let _otp = extract_otp_from_body(&delivered[0]);
    Ok(())
}

async fn assert_doc_request_mail_is_neutral(
    firm_id: i64,
    fake_mail: &MailFake,
    secret_label: &str,
) -> laravel::Result<()> {
    let (doc_status, _, _, _) = outbox_row(firm_id, CATEGORY_PORTAL_DOCUMENT_REQUEST).await?;
    assert_eq!(doc_status, "pending");

    deliver_outbox().await?;
    let sent = fake_mail.sent::<OutboxPlainMail>();
    assert_eq!(sent.len(), 3, "invitation, login code and document request");
    let doc_mail = sent[2].mailable();
    assert!(!doc_mail.subject.contains(secret_label));
    assert!(!doc_mail.body.contains(secret_label));
    assert!(!doc_mail.body.contains("Ação Indenizatória"));
    assert!(!doc_mail.body.contains("1000111-22.2026.8.26.0100"));
    assert!(
        doc_mail.body.ends_with(" https://actaz.test/portal"),
        "{}",
        doc_mail.body
    );
    Ok(())
}

#[laravel::test]
async fn portal_emails_enqueue_encrypted_in_outbox_and_omit_document_label(app: Application) -> laravel::Result<()> {
    let (firm_a, admin_a, _collab, _firm_b, _admin_b, contact, mut legal_case) = setup_fixture().await?;
    let fake_mail = mail::fake();
    let fake_queue = queue::fake();
    invite_contact(&app, &admin_a, &contact).await;

    app.post("/portal/entrar")
        .form([("email", "ana@cliente.com.br")])
        .await
        .assert_redirect_to("/portal/codigo");
    fake_mail.assert_nothing_sent();
    fake_queue.assert_pushed::<DeliverMailOutbox>();
    assert_login_outbox_encrypted(firm_a.id, &fake_mail).await?;

    announce_a_request(&firm_a, &mut legal_case, "Laudo Médico Psiquiátrico Confidencial").await?;
    assert_doc_request_mail_is_neutral(firm_a.id, &fake_mail, "Laudo Médico Psiquiátrico Confidencial").await
}

/// Requests one document: the client hears of it once their case is released.
async fn announce_a_request(firm_a: &Firm, legal_case: &mut LegalCase, label: &str) -> laravel::Result<()> {
    let contact_id = legal_case.contact_id.expect("client");
    let req = create!(DocumentRequirement {
        firm_id: firm_a.id,
        legal_case_id: legal_case.id,
        contact_id: contact_id,
        label_encrypted: label.to_string(),
        expected_kind: "outro".to_string(),
        status: "pendente".to_string(),
        manual_validation: false,
        portal_requested: true,
    })
    .await?;

    let origin = "https://actaz.test";
    let notice = portal::notify_open_requests(firm_a, contact_id, origin).await?;
    assert_eq!(notice, RequestNotice::None, "the case is not released");
    let announced = async || {
        DocumentRequirement::find_or_fail(req.id)
            .await
            .map(|r| r.portal_notified_at)
    };
    assert!(announced().await?.is_none());

    update!(legal_case { portal_enabled: true }).await?;
    let notice = portal::notify_open_requests(firm_a, contact_id, origin).await?;
    assert_eq!(notice, RequestNotice::Queued);
    assert!(announced().await?.is_some());
    Ok(())
}

async fn assert_scanner_get_does_not_set_session(app: &Application, token: &str) {
    let get_res = app.get(format!("/portal/magic?token={token}")).await;
    get_res.assert_ok();
    get_res.assert_header("cache-control", "private, no-store");
    get_res.assert_header("referrer-policy", "no-referrer");
    get_res.assert_header("x-robots-tag", "noindex, nofollow");
    let page = get_res.assert_inertia();
    assert_eq!(page.page().component, "Portal/MagicConfirm");
    assert_eq!(page.prop("token").and_then(|v| v.as_str()), Some(token));
    assert_eq!(page.prop("has_token").and_then(|v| v.as_bool()), Some(true));
    assert_eq!(
        page.prop("firm.slug").and_then(|v| v.as_str()),
        Some("gammaro-goncalves")
    );
    let has_portal_cookie = get_res
        .headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .any(|c| c.contains("actaz_portal_session="));
    assert!(!has_portal_cookie, "GET /portal/magic must never set a portal session");
}

#[laravel::test]
async fn magic_link_get_is_scanner_safe_and_post_consumes_once(app: Application) -> laravel::Result<()> {
    let (_firm_a, admin_a, _collab, _firm_b, _admin_b, contact, _case) = setup_fixture().await?;
    let fake_mail = mail::fake();
    invite_contact(&app, &admin_a, &contact).await;

    app.post("/portal/entrar")
        .form([("email", "ana@cliente.com.br")])
        .await
        .assert_redirect_to("/portal/codigo");
    deliver_outbox().await?;
    let token = extract_magic_token_from_body(&login_mail_bodies(&fake_mail)[0]);

    for _ in 0..2 {
        assert_scanner_get_does_not_set_session(&app, &token).await;
    }

    let open_count = PortalLoginToken::query()
        .filter(PortalLoginToken::contact_id.eq(contact.id) & PortalLoginToken::consumed_at.is_null())
        .count()
        .await?;
    assert_eq!(open_count, 1, "GET /portal/magic must leave token unconsumed");

    let login_res = app.post("/portal/magic").form([("token", token.as_str())]).await;
    login_res.assert_redirect_to("/portal");
    app.get("/portal").with_cookies_from(&login_res).await.assert_ok();

    app.post("/portal/magic")
        .form([("token", token.as_str())])
        .await
        .assert_redirect_to("/portal/entrar");
    Ok(())
}

async fn request_and_extract_magic(app: &Application, fake_mail: &MailFake, index: usize) -> laravel::Result<String> {
    app.post("/portal/entrar")
        .form([("email", "ana@cliente.com.br")])
        .await
        .assert_redirect_to("/portal/codigo");
    deliver_outbox().await?;
    Ok(extract_magic_token_from_body(&login_mail_bodies(fake_mail)[index]))
}

#[laravel::test]
async fn second_login_request_preserves_first_unused_magic_link_until_login(app: Application) -> laravel::Result<()> {
    let (_firm_a, admin_a, _collab, _firm_b, _admin_b, contact, _case) = setup_fixture().await?;
    let fake_mail = mail::fake();
    invite_contact(&app, &admin_a, &contact).await;

    let magic_1 = request_and_extract_magic(&app, &fake_mail, 0).await?;
    app.travel(61.seconds());
    let magic_2 = request_and_extract_magic(&app, &fake_mail, 1).await?;

    let open_count = PortalLoginToken::query()
        .filter(PortalLoginToken::contact_id.eq(contact.id) & PortalLoginToken::consumed_at.is_null())
        .count()
        .await?;
    assert_eq!(open_count, 2, "both unused tokens should coexist before login");

    app.post("/portal/magic")
        .form([("token", magic_1.as_str())])
        .await
        .assert_redirect_to("/portal");

    app.post("/portal/magic")
        .form([("token", magic_2.as_str())])
        .await
        .assert_redirect_to("/portal/entrar");
    Ok(())
}

#[laravel::test]
async fn per_ip_hourly_cap_blocks_abusive_ip_without_blocking_other_ips(app: Application) -> laravel::Result<()> {
    let (_firm_a, admin_a, _collab, _firm_b, _admin_b, contact, _case) = setup_fixture().await?;
    let _mail = mail::fake();
    invite_contact(&app, &admin_a, &contact).await;

    let attacker_ip = [203, 0, 113, 10];
    for burst in 0..3 {
        if burst > 0 {
            app.travel(61.seconds());
        }
        for _ in 0..5 {
            app.post("/portal/entrar")
                .with_ip(attacker_ip)
                .form([("email", "unknown@cliente.com.br")])
                .await
                .assert_redirect_to("/portal/codigo");
        }
    }

    app.travel(61.seconds());
    app.post("/portal/entrar")
        .with_ip(attacker_ip)
        .form([("email", "unknown@cliente.com.br")])
        .await
        .assert_status(429);

    app.post("/portal/entrar")
        .with_ip([203, 0, 113, 99])
        .form([("email", "ana@cliente.com.br")])
        .await
        .assert_redirect_to("/portal/codigo");
    Ok(())
}

#[laravel::test]
async fn per_firm_auth_rate_limit_throttles_cross_ip_flood(app: Application) -> laravel::Result<()> {
    let _fixture = setup_fixture().await?;
    let _mail = mail::fake();

    for i in 1_u8..=60 {
        app.post("/portal/magic")
            .with_ip([198, 51, 100, i])
            .form([("token", "nonexistent-token")])
            .await
            .assert_redirect_to("/portal/entrar");
    }

    app.post("/portal/magic")
        .with_ip([198, 51, 100, 200])
        .form([("token", "nonexistent-token")])
        .await
        .assert_status(429);
    Ok(())
}

#[laravel::test]
async fn failed_otp_lockout_preserves_unused_magic_link(app: Application) -> laravel::Result<()> {
    let (_firm_a, admin_a, _collab, _firm_b, _admin_b, contact, _case) = setup_fixture().await?;
    let fake_mail = mail::fake();
    invite_contact(&app, &admin_a, &contact).await;

    let magic = request_and_extract_magic(&app, &fake_mail, 0).await?;
    for _ in 0..5 {
        app.post("/portal/codigo")
            .form([("email", "ana@cliente.com.br"), ("code", "000000")])
            .await
            .assert_redirect();
    }

    let login_res = app.post("/portal/magic").form([("token", magic.as_str())]).await;
    login_res.assert_redirect_to("/portal");
    app.get("/portal").with_cookies_from(&login_res).await.assert_ok();
    Ok(())
}
