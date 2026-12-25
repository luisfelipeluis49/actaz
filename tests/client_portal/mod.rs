mod auth;
mod lifecycle;
mod logout;
mod outbox_and_hardening;
mod shared_email;
mod visibility;

use app::jobs::DeliverMailOutbox;
use app::mail::OutboxPlainMail;
use app::models::{Contact, Firm, FirmUser, LegalCase, Profile, User};
use app::services::agents::{
    AgentCompletion, BoxFuture, CompletionRequest, Embedding, EmbeddingRequest, LlmError, LlmProvider, TokenUsage,
};
use laravel::Application;
use laravel::mail::MailFake;
use laravel::model::create;
use laravel::testing::{MakesHttpRequests, TestResponse};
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

/// Delivers all pending outbox e-mails synchronously in tests.
async fn deliver_outbox() -> laravel::Result<()> {
    DeliverMailOutbox::default().handle().await
}

/// Requests a portal login code for `email`, delivers the outbox, then submits the OTP.
async fn login_portal(app: &Application, mail: &MailFake, email: &str) -> TestResponse {
    app.post("/portal/entrar").form([("email", email)]).await;
    deliver_outbox().await.expect("deliver outbox");
    let sent = mail.sent::<OutboxPlainMail>();
    let otp = extract_otp_from_body(&sent.last().expect("login mail").mailable().body);
    app.post("/portal/codigo")
        .form([("email", email), ("code", otp.as_str())])
        .await
}
