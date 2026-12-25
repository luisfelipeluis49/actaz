mod client_change;
mod generation;
mod guard;
mod lifecycle;
mod moved_publication;
mod whatsapp_send;
mod workflow;

use std::sync::Arc;

use app::config::services::Gemini;
use app::jobs::DeliverMailOutbox;
use app::mail::OutboxPlainMail;
use app::models::case_act_explanation::CaseActExplanation;
use app::models::{Contact, Firm, LegalCase, Publication, User};
use app::services::agents::LlmProvider;
use app::services::case_act_explanations::{GenerateDraftInput, generate_draft};
use laravel::mail;
use laravel::model::create;
use laravel::testing::{TestResponse, prelude::*};
use laravel::time::civil;

use crate::common::agents::setup_firm_and_admin;
use crate::common::gemini_transport::FakeGeminiTransport;

pub fn app_with_gemini() -> Application {
    app::testing::configure()
        .with_env("GEMINI_API_KEY", "synthetic-test-key")
        .with_env("GEMINI_PAID_SERVICES", "true")
        .create()
}

pub struct CaseFixture {
    pub firm: Firm,
    pub admin: User,
    pub contact: Contact,
    pub legal_case: LegalCase,
    pub publication: Publication,
}

pub async fn seed_open_case_with_publication(raw_text: &str) -> laravel::Result<CaseFixture> {
    app::seeders::database().await?;
    let (mut firm, admin, _) = setup_firm_and_admin().await?;
    crate::common::pii_support::enable_erp_ai(&mut firm, &admin).await?;
    let contact = create!(Contact {
        firm_id: firm.id,
        contact_type: "client".to_string(),
        is_company: false,
        status: "active".to_string(),
        source: "manual".to_string(),
        name: "Maria Cliente".to_string(),
        email: Some("maria.cliente@example.test".to_string()),
        phone: Some("5511999990001".to_string()),
    })
    .await?;
    let legal_case = create!(LegalCase {
        firm_id: firm.id,
        contact_id: Some(contact.id),
        responsible_user_id: Some(admin.id),
        title: "Ação Indenizatória".to_string(),
        case_type: "judicial".to_string(),
        case_number: Some("0001234-56.2026.8.26.0100".to_string()),
        court: Some("TJSP".to_string()),
        status: "active".to_string(),
        portal_enabled: true,
    })
    .await?;
    let publication = seed_publication(firm.id, &legal_case, raw_text).await?;
    Ok(CaseFixture {
        firm,
        admin,
        contact,
        legal_case,
        publication,
    })
}

async fn seed_publication(firm_id: i64, legal_case: &LegalCase, raw_text: &str) -> laravel::Result<Publication> {
    let availability = civil::date(2026, 12, 20);
    create!(Publication {
        firm_id: firm_id,
        source: "djen".to_string(),
        source_id: format!("djen-{}", legal_case.id),
        tribunal: "TJSP".to_string(),
        case_number: legal_case.case_number.clone(),
        availability_date: availability,
        publication_date: Some(availability),
        raw_text: raw_text.to_string(),
        raw_payload: json!({}),
        content_sha256: "a".repeat(64),
        legal_case_id: Some(legal_case.id),
        status: "matched".to_string(),
        first_seen_at: laravel::now(),
        last_seen_at: laravel::now(),
    })
    .await
}

pub async fn run_generate_for_publication(
    fix: &CaseFixture,
    provider: Arc<dyn LlmProvider>,
    is_initial_backfill: bool,
) -> laravel::Result<Option<CaseActExplanation>> {
    let gemini = Gemini {
        api_key: Some("synthetic-test-key".to_string()),
        paid_services: true,
        ..Gemini::default()
    };
    generate_draft(
        GenerateDraftInput {
            firm: &fix.firm,
            actor_user_id: Some(fix.admin.id),
            case_id: fix.legal_case.id,
            source_kind: "publication",
            source_id: fix.publication.id,
            act_kind: Some("despacho"),
            is_initial_backfill,
        },
        &gemini,
        Arc::new(FakeGeminiTransport::default()),
        Some(&provider),
    )
    .await
}

pub async fn login_portal_client(app: &Application, fix: &CaseFixture) -> laravel::Result<TestResponse> {
    let fake_mail = mail::fake();
    app.post(format!("/erp/crm/contacts/{}/portal/convite", fix.contact.id))
        .acting_as(&fix.admin)
        .await
        .assert_redirect();
    let email = fix.contact.email.as_deref().expect("contact email");
    app.post("/portal/entrar").form([("email", email)]).await;
    DeliverMailOutbox::default().handle().await?;
    let sent = fake_mail.sent::<OutboxPlainMail>();
    let otp = sent
        .iter()
        .flat_map(|mail| mail.mailable().body.lines())
        .filter_map(|line| line.strip_prefix("Código de acesso: "))
        .next_back()
        .expect("portal login mail")
        .trim()
        .to_string();
    let res = app
        .post("/portal/codigo")
        .form([("email", email), ("code", otp.as_str())])
        .await;
    res.assert_redirect();
    Ok(res)
}
