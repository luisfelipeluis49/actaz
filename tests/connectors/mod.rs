use std::sync::Mutex;

use app::models::connector::USE_CONNECTORS_PERMISSION;
use app::models::{Firm, FirmUser, Permission, Profile, ProfilePermission, User, record_activity};
use app::services::agents::{
    AgentCompletion, BoxFuture, CompletionRequest, Embedding, EmbeddingRequest, LlmError, LlmProvider, ToolCall,
};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::json;

mod agent_tool;
mod approvals;
mod connect;
mod import;
mod proposals;
mod rotation;
mod transport;

struct Fixture {
    firm_a: Firm,
    firm_b: Firm,
    admin_a: User,
    lawyer_a: User,
    no_perm_a: User,
    admin_b: User,
}

async fn user_by_email(email: &str) -> laravel::Result<User> {
    User::query()
        .filter(User::email.eq(email))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

async fn profile_by_name(name: &str) -> laravel::Result<Profile> {
    Profile::query()
        .filter(Profile::name.eq(name))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

async fn setup_fixture() -> laravel::Result<Fixture> {
    let admin_a = user_by_email("admin@gammarogoncalves.com.br").await?;
    let firm_a = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first()
        .await?
        .expect("demo firm");
    let lawyer_a = user_by_email("autonomo@gammarogoncalves.com.br").await?;
    let no_perm_a = user_by_email("colaborador@gammarogoncalves.com.br").await?;

    let autonomous = profile_by_name("AutonomousLawyer").await?;
    for key in [USE_CONNECTORS_PERMISSION, "law.vault.manage", "law.vault.view"] {
        if let Some(perm) = Permission::query().filter(Permission::key.eq(key)).first().await? {
            let exists = ProfilePermission::query()
                .filter(ProfilePermission::profile_id.eq(autonomous.id) & ProfilePermission::permission_id.eq(perm.id))
                .exists()
                .await?;
            if !exists {
                create!(ProfilePermission {
                    profile_id: autonomous.id,
                    permission_id: perm.id,
                })
                .await?;
            }
        }
    }

    let firm_b = create!(Firm::factory() {
        name: "Escritório B".to_string(),
        slug: "escritorio-b".to_string(),
    })
    .await?;
    let admin_b = create!(User::factory() {
        name: "Admin B".to_string(),
        email: "admin-b-conn@example.com".to_string(),
    })
    .await?;
    let admin_profile = profile_by_name("Administrator").await?;
    create!(FirmUser {
        firm_id: firm_b.id,
        user_id: admin_b.id,
        profile_id: admin_profile.id,
        active: true,
    })
    .await?;

    let _ = record_activity(Some(firm_a.id), Some(admin_a.id), "test.init", None, None, json!({})).await;

    Ok(Fixture {
        firm_a,
        firm_b,
        admin_a,
        lawyer_a,
        no_perm_a,
        admin_b,
    })
}

fn app_with_ms() -> Application {
    app::testing::configure()
        .with_env("MICROSOFT_CLIENT_ID", "ms-client-123")
        .with_env("MICROSOFT_CLIENT_SECRET", "ms-secret-456")
        .with_env("MICROSOFT_TENANT", "organizations")
        .create()
}

async fn enable_ms_for_firm(firm: &mut Firm, admin: &User) -> laravel::Result<()> {
    let mut id = firm.public_site_identity.clone().unwrap_or_default();
    id.microsoft_connector_enabled = true;
    id.microsoft_connector_confirmed_on = Some("2026-12-05".to_string());
    id.microsoft_connector_confirmed_by = Some(admin.id);
    id.microsoft_connector_revision += 1;
    update!(firm {
        public_site_identity: Some(id),
    })
    .await?;
    Ok(())
}

fn extract_query_param(url: &str, name: &str) -> Option<String> {
    let query = url.split_once('?')?.1;
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=')
            && k == name
        {
            return Some(v.to_string());
        }
    }
    None
}

#[derive(Default)]
struct ScriptedConnectorAgentLlm {
    step: Mutex<usize>,
}

impl LlmProvider for ScriptedConnectorAgentLlm {
    fn complete<'a>(&'a self, _req: &'a CompletionRequest) -> BoxFuture<'a, Result<AgentCompletion, LlmError>> {
        Box::pin(async move {
            let mut step = self.step.lock().expect("lock step");
            let current = *step;
            *step += 1;
            match current {
                0 => Ok(AgentCompletion {
                    content:
                        r#"{"subtasks":[{"agent_type":"documentos","objective":"Buscar contrato no Microsoft 365"}]}"#
                            .to_string(),
                    tool_calls: Vec::new(),
                    citations: Vec::new(),
                    usage: None,
                    provider: "fake".to_string(),
                    model: "fake".to_string(),
                    finish_reason: Some("stop".to_string()),
                    request_id: Some("r1".to_string()),
                    continuation: None,
                }),
                1 => Ok(AgentCompletion {
                    content: String::new(),
                    tool_calls: vec![ToolCall {
                        id: "tc1".to_string(),
                        name: "buscar_arquivos_externos".to_string(),
                        arguments: json!({ "query": "ContratoSigiloso" }),
                    }],
                    citations: Vec::new(),
                    usage: None,
                    provider: "fake".to_string(),
                    model: "fake".to_string(),
                    finish_reason: Some("tool_calls".to_string()),
                    request_id: Some("r2".to_string()),
                    continuation: None,
                }),
                2 => Ok(AgentCompletion {
                    content: "Encontrado metadado do arquivo externo.".to_string(),
                    tool_calls: Vec::new(),
                    citations: Vec::new(),
                    usage: None,
                    provider: "fake".to_string(),
                    model: "fake".to_string(),
                    finish_reason: Some("stop".to_string()),
                    request_id: Some("r3".to_string()),
                    continuation: None,
                }),
                _ => Ok(AgentCompletion {
                    content: "Resumo final sobre arquivos externos encontrados.".to_string(),
                    tool_calls: Vec::new(),
                    citations: Vec::new(),
                    usage: None,
                    provider: "fake".to_string(),
                    model: "fake".to_string(),
                    finish_reason: Some("stop".to_string()),
                    request_id: Some("r4".to_string()),
                    continuation: None,
                }),
            }
        })
    }

    fn embed<'a>(&'a self, _request: &'a EmbeddingRequest) -> BoxFuture<'a, Result<Embedding, LlmError>> {
        Box::pin(async { Err(LlmError::NotConfigured) })
    }
}
