mod auth;
mod document_releases;
mod invitation;
mod lifecycle;
mod login_race;
mod logout;
mod moved_publication;
mod news;
mod notices;
mod outbox_and_hardening;
mod own_files;
mod release;
mod release_ends;
mod release_guards;
mod shared_email;
mod visibility;

use app::jobs::DeliverMailOutbox;
use app::mail::OutboxPlainMail;
use app::models::{Contact, DocumentRequirement, Firm, FirmUser, LegalCase, Profile, User};
use app::services::agents::{
    AgentCompletion, BoxFuture, CompletionRequest, Embedding, EmbeddingRequest, LlmError, LlmProvider, TokenUsage,
};
use laravel::Application;
use laravel::mail::MailFake;
use laravel::model::create;
use laravel::testing::{MakesHttpRequests, TestResponse};
use serde_json::json;
use std::sync::Mutex;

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

async fn setup_fixture() -> laravel::Result<(Firm, User, User, Firm, User, Contact, LegalCase)> {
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

    let (firm_b, admin_b) = create_firm_b_with_admin().await?;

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

/// The second firm used for cross-tenant checks, with its administrator.
async fn create_firm_b_with_admin() -> laravel::Result<(Firm, User)> {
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
    Ok((firm_b, admin_b))
}

/// Invites `contact` to the portal as `admin`.
async fn invite_contact(app: &Application, admin: &User, contact: &Contact) {
    app.post(format!("/erp/crm/contacts/{}/portal/convite", contact.id))
        .acting_as(admin)
        .await
        .assert_redirect();
}

/// Extracts the 6-digit OTP code from a delivered portal login e-mail body.
fn extract_otp_from_body(body: &str) -> String {
    body.lines()
        .find_map(|line| line.strip_prefix("Código de acesso: "))
        .expect("otp line in portal login mail")
        .trim()
        .to_string()
}

/// Extracts the raw magic-link token from a delivered portal login e-mail body.
fn extract_magic_token_from_body(body: &str) -> String {
    body.lines()
        .find_map(|line| line.strip_prefix("Link de acesso: "))
        .and_then(|url| url.split("token=").nth(1))
        .expect("magic token in portal login mail")
        .trim()
        .to_string()
}

/// The bodies of the login e-mails that left, oldest first; invitations and requests are other e-mails.
fn login_mail_bodies(mail: &MailFake) -> Vec<String> {
    mail.sent::<OutboxPlainMail>()
        .iter()
        .map(|sent| sent.mailable().body.clone())
        .filter(|body| body.contains("Código de acesso: "))
        .collect()
}

/// Delivers all pending outbox e-mails synchronously in tests.
async fn deliver_outbox() -> laravel::Result<()> {
    DeliverMailOutbox::default().handle().await
}

/// Requests a portal login code for `email`, delivers the outbox, then submits the OTP.
async fn login_portal(app: &Application, mail: &MailFake, email: &str) -> TestResponse {
    app.post("/portal/entrar").form([("email", email)]).await;
    deliver_outbox().await.expect("deliver outbox");
    let otp = extract_otp_from_body(login_mail_bodies(mail).last().expect("login mail"));
    app.post("/portal/codigo")
        .form([("email", email), ("code", otp.as_str())])
        .await
}

/// Registers a case for the client as staff do, without choosing a level.
async fn new_case_through_the_erp(app: &Application, admin: &User, contact_id: i64) -> laravel::Result<i64> {
    app.post("/erp/juridico/processos")
        .acting_as(admin)
        .json(json!({
            "case_type": "judicial",
            "status": "active",
            "title": "Ação cadastrada pela equipe",
            "contact_id": contact_id,
        }))
        .await
        .assert_redirect();
    Ok(LegalCase::query()
        .order_by(LegalCase::id.desc())
        .first_or_fail()
        .await?
        .id)
}

/// Turns the release of a case to its client on or off.
async fn release_case(app: &Application, admin: &User, case_id: i64, released: bool) -> TestResponse {
    app.put(format!("/erp/juridico/cases/{case_id}/portal"))
        .acting_as(admin)
        .json(json!({ "portal_enabled": released }))
        .await
}

/// Asks the case's client for one document in the portal, and returns the request.
async fn request_document(app: &Application, admin: &User, legal_case: &LegalCase) -> laravel::Result<i64> {
    let requirement = create!(DocumentRequirement {
        firm_id: legal_case.firm_id,
        legal_case_id: legal_case.id,
        contact_id: legal_case.contact_id.expect("client"),
        label_encrypted: "Comprovante de residência".to_string(),
        expected_kind: "comprovante_residencia".to_string(),
        status: "pendente".to_string(),
        manual_validation: false,
        portal_requested: false,
    })
    .await?;
    app.put(format!(
        "/erp/juridico/processos/{}/documentos-exigidos/{}/portal",
        legal_case.id, requirement.id
    ))
    .acting_as(admin)
    .form([("portal_requested", "1")])
    .await
    .assert_redirect();
    Ok(requirement.id)
}

/// Sends a PDF for a request, as the client signed in as `login`.
async fn upload_file(app: &Application, login: &TestResponse, requirement_id: i64) -> TestResponse {
    let boundary = "----actazportalboundary";
    app.post(format!("/portal/solicitacoes/{requirement_id}/upload"))
        .with_cookies_from(login)
        .header("sec-fetch-site", "same-origin")
        .header("content-type", format!("multipart/form-data; boundary={boundary}"))
        .body(multipart_body(
            boundary,
            "file",
            "doc.pdf",
            "application/pdf",
            &minimal_pdf(),
        ))
        .await
}
