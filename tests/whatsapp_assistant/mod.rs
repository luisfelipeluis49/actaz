mod ai_off;
mod connection;
mod foreign_numbers;
mod gateway;
mod intake;
mod kept_apart;
mod known_clients;
mod meanwhile;
mod moved_number;
mod operations;
mod portal_access;
mod registration;
mod security_hardening;
mod templates_media;
mod turn_limits;
mod unreadable_talk;
mod unreadable_token;

use app::models::firm::{DEFAULT_WEBSITE_TRANSFER_DESTINATION, WebsiteTransferMechanism};
use app::models::{
    Contact, Firm, FirmUser, LegalCase, Permission, PortalAccess, Profile, ProfilePermission, Task, User,
    WhatsappConnection,
};
use app::services::agents::{
    AgentCompletion, BoxFuture, CompletionRequest, Embedding, EmbeddingRequest, FakeLlmProvider, LlmError, LlmProvider,
    TokenUsage,
};
use hmac::{Hmac, KeyInit, Mac};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::json;
use sha2::Sha256;
use std::collections::VecDeque;
use std::sync::Mutex;

#[derive(Default)]
struct ScriptedProvider {
    captured_requests: Mutex<Vec<CompletionRequest>>,
    responses: Mutex<VecDeque<Result<AgentCompletion, LlmError>>>,
}

impl ScriptedProvider {
    fn new(responses: impl IntoIterator<Item = Result<AgentCompletion, LlmError>>) -> Self {
        Self {
            captured_requests: Mutex::new(Vec::new()),
            responses: Mutex::new(responses.into_iter().collect()),
        }
    }

    fn requests(&self) -> Vec<CompletionRequest> {
        self.captured_requests.lock().unwrap().clone()
    }
}

fn default_completion() -> Result<AgentCompletion, LlmError> {
    Ok(AgentCompletion {
        content: r#"{"reply":"Resposta padrão","handover":false,"confidence":"high"}"#.to_string(),
        provider: "fake".to_string(),
        model: "fake-balanced-v1".to_string(),
        tool_calls: Vec::new(),
        citations: Vec::new(),
        finish_reason: Some("completed".to_string()),
        usage: Some(TokenUsage {
            input_tokens: Some(15),
            output_tokens: Some(25),
            thought_tokens: None,
            total_tokens: Some(40),
        }),
        request_id: Some("req-wa-1".to_string()),
        continuation: None,
    })
}

impl LlmProvider for ScriptedProvider {
    fn complete<'a>(&'a self, request: &'a CompletionRequest) -> BoxFuture<'a, Result<AgentCompletion, LlmError>> {
        self.captured_requests.lock().unwrap().push(request.clone());
        let next = self.responses.lock().unwrap().pop_front();
        Box::pin(async move { next.unwrap_or_else(default_completion) })
    }

    fn embed<'a>(&'a self, request: &'a EmbeddingRequest) -> BoxFuture<'a, Result<Embedding, LlmError>> {
        FakeLlmProvider.embed(request)
    }
}

fn sign_payload(secret: &str, body: &[u8]) -> String {
    let mut mac = <Hmac<Sha256> as KeyInit>::new_from_slice(secret.as_bytes()).unwrap();
    mac.update(body);
    format!("sha256={}", hex::encode(mac.finalize().into_bytes()))
}

fn webhook_payload(phone_number_id: &str, wamid: &str, from: &str, body: &str, ts: i64) -> Vec<u8> {
    let contact = json!({
        "profile": { "name": "Maria Silva" },
        "wa_id": from
    });
    let message = json!({
        "from": from,
        "id": wamid,
        "timestamp": ts.to_string(),
        "type": "text",
        "text": { "body": body }
    });
    let value = json!({
        "messaging_product": "whatsapp",
        "metadata": {
            "display_phone_number": "+5511999990000",
            "phone_number_id": phone_number_id
        },
        "contacts": [contact],
        "messages": [message]
    });
    serde_json::to_vec(&json!({
        "object": "whatsapp_business_account",
        "entry": [{
            "id": "waba-1",
            "changes": [{ "field": "messages", "value": value }]
        }]
    }))
    .unwrap()
}

/// Posts a signed webhook delivery and asserts the 200 acknowledgement.
async fn deliver_webhook(app: &Application, body: Vec<u8>) {
    app.post("/webhooks/whatsapp")
        .header("content-type", "application/json")
        .header("x-hub-signature-256", sign_payload("meta-app-secret-123", &body))
        .body(body)
        .await
        .assert_status(200);
}

async fn enable_firm_ai(firm: &mut Firm, user_id: i64, budget: Option<u64>) -> laravel::Result<()> {
    let mut identity = firm.public_site_identity.clone().unwrap_or_default();
    identity.revocation_phone = Some("+55 11 3333-4444".to_string());
    identity.transfer_mechanism = Some(WebsiteTransferMechanism::AnpdStandardContractualClauses);
    identity.transfer_destination_countries = Some(DEFAULT_WEBSITE_TRANSFER_DESTINATION.to_string());
    identity.transfer_basis_confirmed_on = Some("2026-12-06".to_string());
    identity.erp_ai_enabled = true;
    identity.erp_ai_confirmed_on = Some("2026-12-06".to_string());
    identity.erp_ai_confirmed_by = Some(user_id);
    identity.ai_monthly_token_budget = budget;
    update!(firm {
        public_site_identity: Some(identity),
    })
    .await?;
    Ok(())
}

async fn seed_user_with_permission(firm_id: i64, profile_name: &str, perm_key: Option<&str>) -> laravel::Result<User> {
    let user = create!(User::factory() {}).await?;
    let profile = find_or_create_profile(profile_name).await?;
    create!(FirmUser {
        firm_id: firm_id,
        user_id: user.id,
        profile_id: profile.id,
        active: true,
    })
    .await?;
    if let Some(key) = perm_key {
        grant_permission(&profile, key).await?;
    }
    Ok(user)
}

async fn find_or_create_profile(profile_name: &str) -> laravel::Result<Profile> {
    if let Some(profile) = Profile::query().filter(Profile::name.eq(profile_name)).first().await? {
        return Ok(profile);
    }
    create!(Profile {
        name: profile_name.to_string(),
        label_pt: profile_name.to_string(),
        description: format!("Perfil {profile_name}"),
    })
    .await
}

async fn grant_permission(profile: &Profile, key: &str) -> laravel::Result<()> {
    let perm = match Permission::query().filter(Permission::key.eq(key)).first().await? {
        Some(p) => p,
        None => {
            create!(Permission {
                key: key.to_string(),
                area: "crm".to_string(),
                description: "Test permission".to_string(),
            })
            .await?
        }
    };
    let exists = ProfilePermission::query()
        .filter(ProfilePermission::profile_id.eq(profile.id) & ProfilePermission::permission_id.eq(perm.id))
        .first()
        .await?;
    if exists.is_none() {
        create!(ProfilePermission {
            profile_id: profile.id,
            permission_id: perm.id,
        })
        .await?;
    }
    Ok(())
}

fn app_with_whatsapp() -> Application {
    app::testing::configure()
        .with_env("WHATSAPP_APP_SECRET", "meta-app-secret-123")
        .create()
}

fn app_with_whatsapp_and_gemini() -> Application {
    app::testing::configure()
        .with_env("WHATSAPP_APP_SECRET", "meta-app-secret-123")
        .with_env("GEMINI_API_KEY", "synthetic-key")
        .with_env("GEMINI_PAID_SERVICES", "true")
        .create()
}

async fn connect_whatsapp(
    firm_id: i64,
    waba_id: &str,
    phone_number_id: &str,
    access_token: &str,
    verify_token: &str,
) -> laravel::Result<WhatsappConnection> {
    create!(WhatsappConnection {
        firm_id: firm_id,
        waba_id: waba_id.to_string(),
        phone_number_id: phone_number_id.to_string(),
        access_token_encrypted: access_token.to_string(),
        verify_token_encrypted: verify_token.to_string(),
        status: "connected".to_string(),
        revision: 1,
    })
    .await
}

/// A completed fake-provider completion carrying `content`, without usage or request id.
fn completion(content: &str) -> AgentCompletion {
    AgentCompletion {
        content: content.to_string(),
        provider: "fake".to_string(),
        model: "fake-balanced-v1".to_string(),
        tool_calls: Vec::new(),
        citations: Vec::new(),
        finish_reason: Some("completed".to_string()),
        usage: None,
        request_id: None,
        continuation: None,
    }
}

async fn seed_client(firm_id: i64, name: &str, phone: &str) -> laravel::Result<Contact> {
    create!(Contact {
        firm_id: firm_id,
        contact_type: "client".to_string(),
        is_company: false,
        status: "converted".to_string(),
        source: "manual".to_string(),
        name: name.to_string(),
        phone: Some(phone.to_string()),
    })
    .await
}

async fn seed_portal_access(firm_id: i64, contact_id: i64, status: &str) -> laravel::Result<PortalAccess> {
    create!(PortalAccess {
        firm_id: firm_id,
        contact_id: contact_id,
        status: status.to_string(),
        legal_basis: "lgpd_7_v".to_string(),
    })
    .await
}

async fn seed_case(
    firm_id: i64,
    contact_id: i64,
    title: &str,
    portal_summary: Option<&str>,
) -> laravel::Result<LegalCase> {
    create!(LegalCase {
        firm_id: firm_id,
        contact_id: Some(contact_id),
        title: title.to_string(),
        case_type: "judicial".to_string(),
        status: "active".to_string(),
        is_sealed: false,
        portal_enabled: portal_summary.is_some(),
        portal_status_summary_encrypted: portal_summary.map(str::to_string),
    })
    .await
}

/// A completion that reports 15 input and 25 output tokens and carries `request_id`.
fn counted_completion(content: &str, request_id: &str) -> AgentCompletion {
    AgentCompletion {
        usage: Some(TokenUsage {
            input_tokens: Some(15),
            output_tokens: Some(25),
            thought_tokens: None,
            total_tokens: Some(40),
        }),
        request_id: Some(request_id.to_string()),
        ..completion(content)
    }
}

async fn crm_task_count(firm_id: i64) -> laravel::Result<u64> {
    Task::query()
        .filter(Task::firm_id.eq(firm_id) & Task::area.eq("crm"))
        .count()
        .await
}

/// Start of the current hour, the bucket used by the hourly caps.
fn current_hour_start() -> laravel::time::Timestamp {
    let now_secs = laravel::now().timestamp().as_second();
    laravel::time::Timestamp::from_second(now_secs - now_secs.rem_euclid(3600)).unwrap()
}

async fn seed_whatsapp_contact(
    firm_id: i64,
    (contact_type, status): (&str, &str),
    name: &str,
    phone: &str,
) -> laravel::Result<Contact> {
    create!(Contact {
        firm_id: firm_id,
        contact_type: contact_type.to_string(),
        is_company: false,
        status: status.to_string(),
        source: "whatsapp".to_string(),
        name: name.to_string(),
        phone: Some(phone.to_string()),
    })
    .await
}
