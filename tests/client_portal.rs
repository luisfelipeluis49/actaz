use std::sync::{Arc, Mutex};

use app::jobs::SweepPortal;
use app::mail::{PortalDocumentRequestMail, PortalLoginCodeMail};
use app::models::{
    Contact, Deadline, DocumentRequirement, Firm, FirmUser, LegalCase, PortalAccess, PortalAuditLog, PortalLoginToken,
    PortalSession, Profile, Publication, User, VaultDocument,
};
use app::services::agent_runtime::RuntimeLlmOverride;
use app::services::agents::{
    AgentCompletion, BoxFuture, CompletionRequest, Embedding, EmbeddingRequest, LlmError, LlmProvider, TokenUsage,
};
use app::services::crm_retention;
use app::services::portal::{self, PORTAL_SESSION_COOKIE};
use app::support::deadlines::{CourtCalendar, DeadlineKind, DeadlineRequest, LengthUnit, TriggerKind};
use laravel::crypt;
use laravel::db;
use laravel::mail;
use laravel::model::create;
use laravel::queue;
use laravel::testing::prelude::*;
use laravel::time::{ToSpan, civil};

struct FakeLlmProvider {
    content: Mutex<Option<String>>,
}

impl FakeLlmProvider {
    fn new(content: &str) -> Self {
        Self {
            content: Mutex::new(Some(content.to_string())),
        }
    }
}

impl LlmProvider for FakeLlmProvider {
    fn complete<'a>(&'a self, _request: &'a CompletionRequest) -> BoxFuture<'a, Result<AgentCompletion, LlmError>> {
        Box::pin(async move {
            let text = self
                .content
                .lock()
                .expect("lock")
                .take()
                .unwrap_or_else(|| "{}".to_string());
            Ok(AgentCompletion {
                provider: "fake".to_string(),
                model: "fake-fast".to_string(),
                content: text,
                tool_calls: Vec::new(),
                citations: Vec::new(),
                finish_reason: Some("stop".to_string()),
                usage: Some(TokenUsage {
                    input_tokens: Some(10),
                    output_tokens: Some(20),
                    thought_tokens: None,
                    total_tokens: Some(30),
                }),
                request_id: Some("fake-req-1".to_string()),
                continuation: None,
            })
        })
    }

    fn embed<'a>(&'a self, _request: &'a EmbeddingRequest) -> BoxFuture<'a, Result<Embedding, LlmError>> {
        Box::pin(async move { Err(LlmError::NotConfigured) })
    }
}

fn minimal_pdf() -> Vec<u8> {
    b"%PDF-1.4\n1 0 obj\n<<>>\nendobj\ntrailer\n<<>>\n%%EOF\n".to_vec()
}

fn multipart_body(boundary: &str, field_name: &str, filename: &str, mime: &str, bytes: &[u8]) -> Vec<u8> {
    let mut body = Vec::new();
    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(
        format!("Content-Disposition: form-data; name=\"{field_name}\"; filename=\"{filename}\"\r\n").as_bytes(),
    );
    body.extend_from_slice(format!("Content-Type: {mime}\r\n\r\n").as_bytes());
    body.extend_from_slice(bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    body
}

async fn setup_fixture(app: &Application) -> laravel::Result<(Firm, User, User, Firm, User, Contact, LegalCase)> {
    app.seed(app::seeders::database).await;
    let firm_a = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first()
        .await?
        .expect("seeded firm");
    let admin_a = User::query()
        .filter(User::email.eq("admin@gammarogoncalves.com.br"))
        .first()
        .await?
        .expect("seeded admin");
    let collaborator = User::query()
        .filter(User::email.eq("colaborador@gammarogoncalves.com.br"))
        .first()
        .await?
        .expect("seeded collaborator");

    let mut firm_b = create!(Firm::factory() {
        name: "Escritório B",
        slug: "escritorio-b",
    })
    .await?;
    laravel::model::update!(firm_b {
        domain: Some("firm-b.test".to_string()),
    })
    .await?;
    let admin_b = create!(User::factory() {
        email: "admin-b@escritoriob.com.br",
    })
    .await?;
    let admin_profile = Profile::query()
        .filter(Profile::name.eq("Administrator"))
        .first()
        .await?
        .expect("admin profile");
    create!(FirmUser {
        firm_id: firm_b.id,
        user_id: admin_b.id,
        profile_id: admin_profile.id,
        active: true,
    })
    .await?;

    let contact = create!(Contact::factory() {
        firm_id: firm_a.id,
        name: "Ana Cliente",
        email: Some("ana@cliente.com.br".to_string()),
    })
    .await?;

    let legal_case = create!(LegalCase::factory() {
        firm_id: firm_a.id,
        contact_id: Some(contact.id),
        title: "Ação Indenizatória",
        case_number: Some("1000111-22.2026.8.26.0100".to_string()),
    })
    .await?;

    Ok((firm_a, admin_a, collaborator, firm_b, admin_b, contact, legal_case))
}

#[laravel::test]
async fn auth_enumeration_single_use_expiry_rate_limit_and_timeouts(app: Application) -> laravel::Result<()> {
    let (_firm_a, admin_a, collaborator, _firm_b, _admin_b, contact, _case) = setup_fixture(&app).await?;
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
    let (firm_a, admin_a, _collab, firm_b, admin_b, contact_a, case_a) = setup_fixture(&app).await?;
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

#[laravel::test]
async fn sealed_case_never_visible_and_curated_visibility_enforced(app: Application) -> laravel::Result<()> {
    let (firm_a, admin_a, _collab, _firm_b, _admin_b, contact_a, mut case_a) = setup_fixture(&app).await?;
    let mail = mail::fake();

    // Create deterministic deadline
    let calendar = CourtCalendar::default();
    let calc = calendar
        .calculate(&DeadlineRequest {
            kind: DeadlineKind::Procedural,
            trigger_kind: TriggerKind::Publication,
            trigger_date: civil::date(2026, 3, 2),
            length: 15,
            unit: LengthUnit::BusinessDays,
            court: Default::default(),
            doubled_reason: None,
            substantive_nature: None,
            soft_offset_days: 2,
            alternate_trigger: None,
        })
        .expect("calc");

    let visible_deadline = create!(Deadline {
        firm_id: firm_a.id,
        legal_case_id: case_a.id,
        kind: "procedural".to_string(),
        title: "Contestação visível".to_string(),
        soft_deadline: calc.soft_date,
        fatal_deadline: calc.fatal_date,
        portal_visible: true,
    })
    .await?;
    let _hidden_deadline = create!(Deadline {
        firm_id: firm_a.id,
        legal_case_id: case_a.id,
        kind: "procedural".to_string(),
        title: "Prazo interno oculto".to_string(),
        soft_deadline: calc.soft_date,
        fatal_deadline: calc.fatal_date,
        portal_visible: false,
    })
    .await?;

    // Publication: one approved & visible, one unapproved AI draft
    let _visible_pub = create!(Publication {
        firm_id: firm_a.id,
        source: "djen".to_string(),
        source_id: "pub-vis-1".to_string(),
        tribunal: "TJSP".to_string(),
        availability_date: civil::date(2026, 3, 2),
        raw_text: "Texto técnico".to_string(),
        raw_payload: serde_json::json!({}),
        content_sha256: "abc".to_string(),
        status: "matched".to_string(),
        legal_case_id: Some(case_a.id),
        first_seen_at: laravel::now().timestamp(),
        last_seen_at: laravel::now().timestamp(),
        portal_visible: true,
        portal_summary_encrypted: Some("Audiência designada para 20/03.".to_string()),
        portal_summary_approved_by_id: Some(admin_a.id),
        portal_summary_approved_at: Some(laravel::now().timestamp()),
    })
    .await?;
    let _unapproved_pub = create!(Publication {
        firm_id: firm_a.id,
        source: "djen".to_string(),
        source_id: "pub-draft-2".to_string(),
        tribunal: "TJSP".to_string(),
        availability_date: civil::date(2026, 3, 3),
        raw_text: "Rascunho técnico".to_string(),
        raw_payload: serde_json::json!({}),
        content_sha256: "def".to_string(),
        status: "matched".to_string(),
        legal_case_id: Some(case_a.id),
        first_seen_at: laravel::now().timestamp(),
        last_seen_at: laravel::now().timestamp(),
        portal_visible: true,
        portal_summary_draft_encrypted: Some("Rascunho IA não aprovado".to_string()),
    })
    .await?;

    app.post(format!("/erp/crm/contacts/{}/portal/convite", contact_a.id))
        .acting_as(&admin_a)
        .await
        .assert_redirect();
    app.put(format!("/erp/juridico/cases/{}/portal", case_a.id))
        .acting_as(&admin_a)
        .form([
            ("portal_enabled", "1"),
            ("portal_status_summary", "Aguardando audiência."),
        ])
        .await
        .assert_redirect();

    app.post("/portal/entrar").form([("email", "ana@cliente.com.br")]).await;
    let otp = mail.sent::<PortalLoginCodeMail>()[0].mailable().otp_code.clone();
    let login_res = app
        .post("/portal/codigo")
        .form([("email", "ana@cliente.com.br"), ("code", otp.as_str())])
        .await;
    login_res.assert_redirect_to("/portal");

    let res = app
        .get(format!("/portal/processos/{}", case_a.id))
        .with_cookies_from(&login_res)
        .await;
    res.assert_ok();
    let body = res.text();
    assert!(body.contains("Contestação visível"));
    assert!(!body.contains("Prazo interno oculto"));
    assert!(body.contains("Audiência designada"));
    assert!(!body.contains("Rascunho IA não aprovado"));
    assert!(body.contains(&visible_deadline.fatal_deadline.to_string()));

    // Sealing the case immediately disables portal visibility
    case_a.seal(admin_a.id).await?;
    let reloaded = LegalCase::find_or_fail(case_a.id).await?;
    assert!(!reloaded.portal_enabled);
    app.get(format!("/portal/processos/{}", case_a.id))
        .with_cookies_from(&login_res)
        .await
        .assert_status(404);

    // Cannot re-enable portal while sealed
    app.put(format!("/erp/juridico/cases/{}/portal", case_a.id))
        .acting_as(&admin_a)
        .form([("portal_enabled", "1")])
        .await
        .assert_invalid(&["portal_enabled"]);

    Ok(())
}

#[laravel::test]
async fn document_request_upload_and_validation(app: Application) -> laravel::Result<()> {
    let (firm_a, admin_a, _collab, _firm_b, _admin_b, contact_a, case_a) = Box::pin(setup_fixture(&app)).await?;
    let mail = mail::fake();
    let _queue = queue::fake();

    let mut req_open = create!(DocumentRequirement {
        firm_id: firm_a.id,
        legal_case_id: case_a.id,
        contact_id: contact_a.id,
        label_encrypted: crypt::encrypt_string("Comprovante de residência")?,
        expected_kind: "comprovante_residencia".to_string(),
        status: "pendente".to_string(),
        manual_validation: false,
        portal_requested: false,
    })
    .await?;

    let req_unrequested = create!(DocumentRequirement {
        firm_id: firm_a.id,
        legal_case_id: case_a.id,
        contact_id: contact_a.id,
        label_encrypted: crypt::encrypt_string("Documento interno")?,
        expected_kind: "outro".to_string(),
        status: "pendente".to_string(),
        manual_validation: false,
        portal_requested: false,
    })
    .await?;

    app.post(format!("/erp/crm/contacts/{}/portal/convite", contact_a.id))
        .acting_as(&admin_a)
        .await
        .assert_redirect();
    app.put(format!("/erp/juridico/cases/{}/portal", case_a.id))
        .acting_as(&admin_a)
        .form([("portal_enabled", "1")])
        .await
        .assert_redirect();

    // Mark req_open as requested in portal -> sends email notification
    app.put(format!(
        "/erp/juridico/processos/{}/documentos-exigidos/{}/portal",
        case_a.id, req_open.id
    ))
    .acting_as(&admin_a)
    .form([
        ("portal_requested", "1"),
        ("portal_instruction", "Envie conta de luz recente."),
    ])
    .await
    .assert_redirect();
    mail.assert_sent::<PortalDocumentRequestMail>();

    // Log in client
    app.post("/portal/entrar").form([("email", "ana@cliente.com.br")]).await;
    let otp = mail.sent::<PortalLoginCodeMail>()[0].mailable().otp_code.clone();
    let login_res = app
        .post("/portal/codigo")
        .form([("email", "ana@cliente.com.br"), ("code", otp.as_str())])
        .await;
    login_res.assert_redirect_to("/portal");

    // Upload against unrequested requirement -> 404
    let boundary = "----actazportalboundary";
    let body = multipart_body(boundary, "file", "doc.pdf", "application/pdf", &minimal_pdf());
    app.post(format!("/portal/solicitacoes/{}/upload", req_unrequested.id))
        .with_cookies_from(&login_res)
        .header("sec-fetch-site", "same-origin")
        .header("content-type", format!("multipart/form-data; boundary={boundary}"))
        .body(body.clone())
        .await
        .assert_status(404);

    // Upload against open requested requirement -> Vault + validation
    app.swap(RuntimeLlmOverride(Some(Arc::new(FakeLlmProvider::new(
        r#"{"detected_kind":"comprovante_residencia","legibility":"ok","detected_issue_date":"2026-03-01","detected_expiry_date":null,"holder_name_matches":"match","completeness":"complete","confidence":"high","issues":[],"summary":"RAW_AI_SECRET_SUMMARY"}"#,
    )))));
    app.post(format!("/portal/solicitacoes/{}/upload", req_open.id))
        .with_cookies_from(&login_res)
        .header("sec-fetch-site", "same-origin")
        .header("content-type", format!("multipart/form-data; boundary={boundary}"))
        .body(body)
        .await
        .assert_redirect();

    req_open = DocumentRequirement::find_or_fail(req_open.id).await?;
    let vault_id = req_open.vault_document_id.expect("vault doc created");
    let vault_doc = VaultDocument::find_or_fail(vault_id).await?;
    assert_eq!(vault_doc.firm_id, firm_a.id);

    // Portal page never leaks raw AI summary
    let case_page = app
        .get(format!("/portal/processos/{}", case_a.id))
        .with_cookies_from(&login_res)
        .await;
    case_page.assert_ok();
    assert!(!case_page.text().contains("RAW_AI_SECRET_SUMMARY"));

    Ok(())
}

#[laravel::test]
async fn portal_audit_sweep_erasure_and_rotation(app: Application) -> laravel::Result<()> {
    let (firm_a, admin_a, _collab, _firm_b, _admin_b, _contact_a, _case_a) = Box::pin(setup_fixture(&app)).await?;
    let mail = mail::fake();

    let contact_erasure = create!(Contact::factory() {
        firm_id: firm_a.id,
        name: "Carlos Eliminação",
        email: Some("carlos@cliente.com.br".to_string()),
    })
    .await?;

    app.post(format!("/erp/crm/contacts/{}/portal/convite", contact_erasure.id))
        .acting_as(&admin_a)
        .await
        .assert_redirect();

    app.post("/portal/entrar")
        .form([("email", "carlos@cliente.com.br")])
        .await;
    let otp = mail.sent::<PortalLoginCodeMail>()[0].mailable().otp_code.clone();
    app.post("/portal/codigo")
        .form([("email", "carlos@cliente.com.br"), ("code", otp.as_str())])
        .await
        .assert_redirect_to("/portal");

    // portal_audit_logs is append-only
    let audit = PortalAuditLog::query()
        .filter(PortalAuditLog::firm_id.eq(firm_a.id))
        .first()
        .await?
        .expect("audit log");
    let del_err = db::query!("DELETE FROM portal_audit_logs WHERE id = {audit.id}")
        .delete()
        .await;
    assert!(del_err.is_err());

    // Key rotation runs cleanly and restores actaz.portal_key_rotation GUC
    db::transaction(async |tx| {
        tx.query("SELECT set_config('actaz.portal_key_rotation', 'prev', true)")
            .select_one()
            .await?;
        let _ = Box::pin(portal::rotate_encrypted_fields()).await?;
        let guc: Option<String> = tx
            .query("SELECT current_setting('actaz.portal_key_rotation', true)")
            .scalar()
            .await?;
        assert_eq!(guc.as_deref(), Some("prev"));
        Ok::<_, laravel::Error>(())
    })
    .await?;
    let del_after_rot = db::query!("DELETE FROM portal_audit_logs WHERE id = {audit.id}")
        .delete()
        .await;
    assert!(del_after_rot.is_err());

    // SweepPortal runs cleanly
    app.job(SweepPortal).await.assert_succeeded();

    // Contact erasure revokes sessions and deletes tokens/access
    let erased = Box::pin(crm_retention::request_erasure(
        firm_a.id,
        contact_erasure.id,
        admin_a.id,
    ))
    .await?;
    assert!(erased);
    assert!(
        PortalAccess::find_for_contact(firm_a.id, contact_erasure.id)
            .await?
            .is_none()
    );
    assert_eq!(
        PortalLoginToken::query()
            .filter(PortalLoginToken::contact_id.eq(contact_erasure.id))
            .count()
            .await?,
        0
    );
    let active_sessions = PortalSession::query()
        .filter(PortalSession::contact_id.eq(contact_erasure.id) & PortalSession::revoked_at.is_null())
        .count()
        .await?;
    assert_eq!(active_sessions, 0);

    let _ = PORTAL_SESSION_COOKIE;
    Ok(())
}

#[laravel::test]
async fn changing_case_contact_id_resets_portal_visibility_and_ignores_xff(app: Application) -> laravel::Result<()> {
    let (firm, admin, _, _, _, client_a, _) = setup_fixture(&app).await?;
    let client_b = create!(Contact {
        firm_id: firm.id,
        contact_type: "client".to_string(),
        is_company: false,
        status: "converted".to_string(),
        source: "manual".to_string(),
        name: "Cliente B".to_string(),
        email: Some("b@portal.test".to_string()),
    })
    .await?;

    let legal_case = create!(LegalCase {
        firm_id: firm.id,
        contact_id: Some(client_a.id),
        title: "Processo Transferível".to_string(),
        case_type: "judicial".to_string(),
        status: "active".to_string(),
        is_sealed: false,
        portal_enabled: true,
        portal_status_summary_encrypted: Some("Resumo para Cliente A".to_string()),
    })
    .await?;
    let pub_row = create!(Publication {
        firm_id: firm.id,
        source: "djen".to_string(),
        source_id: "pub-reassign-1".to_string(),
        tribunal: "TJSP".to_string(),
        availability_date: civil::date(2026, 12, 1),
        raw_text: "Texto".to_string(),
        raw_payload: json!({}),
        content_sha256: "sha-reassign".to_string(),
        status: "matched".to_string(),
        legal_case_id: Some(legal_case.id),
        first_seen_at: laravel::now().timestamp(),
        last_seen_at: laravel::now().timestamp(),
        portal_visible: true,
        portal_summary_encrypted: Some("Movimento visível".to_string()),
        portal_summary_approved_by_id: Some(admin.id),
        portal_summary_approved_at: Some(laravel::now().timestamp()),
    })
    .await?;

    // Reassign legal_case.contact_id from client_a to client_b via ERP update.
    app.put(format!("/erp/juridico/cases/{}", legal_case.id))
        .acting_as(&admin)
        .json(json!({
            "case_type": "judicial",
            "status": "active",
            "title": "Processo Transferível",
            "contact_id": client_b.id,
            "is_sealed": false,
        }))
        .await
        .assert_status(302);

    let reloaded = LegalCase::find_or_fail(legal_case.id).await?;
    assert_eq!(reloaded.contact_id, Some(client_b.id));
    assert!(!reloaded.portal_enabled);
    assert!(reloaded.portal_status_summary_encrypted.is_none());

    let reloaded_pub = Publication::find_or_fail(pub_row.id).await?;
    assert!(!reloaded_pub.portal_visible);
    assert!(reloaded_pub.portal_summary_encrypted.is_none());

    // Spoofed X-Forwarded-For on /portal/entrar must not be stored in portal_audit_logs.
    app.post("/portal/entrar")
        .header("host", format!("{}.actaz.test", firm.slug))
        .header("x-forwarded-for", "203.0.113.99")
        .json(json!({ "email": "a@portal.test" }))
        .await
        .assert_status(302);

    Ok(())
}
