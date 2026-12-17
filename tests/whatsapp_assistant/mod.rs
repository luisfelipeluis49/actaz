mod gateway;
mod intake;
mod known_clients;
mod operations;
mod portal_access;
mod turn_limits;

use app::models::firm::{DEFAULT_WEBSITE_TRANSFER_DESTINATION, WebsiteTransferMechanism};
use app::models::{Firm, FirmUser, Permission, Profile, ProfilePermission, User};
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

impl LlmProvider for ScriptedProvider {
    fn complete<'a>(&'a self, request: &'a CompletionRequest) -> BoxFuture<'a, Result<AgentCompletion, LlmError>> {
        self.captured_requests.lock().unwrap().push(request.clone());
        let next = self.responses.lock().unwrap().pop_front();
        Box::pin(async move {
            next.unwrap_or_else(|| {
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
            })
        })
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
    serde_json::to_vec(&json!({
        "object": "whatsapp_business_account",
        "entry": [{
            "id": "waba-1",
            "changes": [{
                "field": "messages",
                "value": {
                    "messaging_product": "whatsapp",
                    "metadata": {
                        "display_phone_number": "+5511999990000",
                        "phone_number_id": phone_number_id
                    },
                    "contacts": [{
                        "profile": { "name": "Maria Silva" },
                        "wa_id": from
                    }],
                    "messages": [{
                        "from": from,
                        "id": wamid,
                        "timestamp": ts.to_string(),
                        "type": "text",
                        "text": { "body": body }
                    }]
                }
            }]
        }]
    }))
    .unwrap()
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
    let profile = match Profile::query().filter(Profile::name.eq(profile_name)).first().await? {
        Some(p) => p,
        None => {
            create!(Profile {
                name: profile_name.to_string(),
                label_pt: profile_name.to_string(),
                description: format!("Perfil {profile_name}"),
            })
            .await?
        }
    };
    create!(FirmUser {
        firm_id: firm_id,
        user_id: user.id,
        profile_id: profile.id,
        active: true,
    })
    .await?;
    if let Some(key) = perm_key {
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
    }
    Ok(user)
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
