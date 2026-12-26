use std::sync::Mutex;

use app::models::connector::{PROVIDER_MICROSOFT_365, STATUS_CONNECTED, USE_CONNECTORS_PERMISSION};
use app::models::{
    AgentRun, AgentSession, AgentSubtask, Firm, FirmUser, Permission, Profile, ProfilePermission, User, record_activity,
};
use app::services::agents::{
    AgentCompletion, BoxFuture, CompletionRequest, Embedding, EmbeddingRequest, LlmError, LlmProvider, ToolCall,
};
use laravel::model::{create, update};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::{crypt, db};
use serde_json::json;

mod agent_tool;
mod approvals;
mod connect;
mod import;
mod proposals;
mod rotation;
mod transport;
mod unreadable;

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

/// Grants `key` to `profile` when the permission exists and the profile does not hold it yet.
async fn ensure_profile_permission(profile: &Profile, key: &str) -> laravel::Result<()> {
    let Some(perm) = Permission::query().filter(Permission::key.eq(key)).first().await? else {
        return Ok(());
    };
    let exists = ProfilePermission::query()
        .filter(ProfilePermission::profile_id.eq(profile.id) & ProfilePermission::permission_id.eq(perm.id))
        .exists()
        .await?;
    if !exists {
        create!(ProfilePermission {
            profile_id: profile.id,
            permission_id: perm.id,
        })
        .await?;
    }
    Ok(())
}

/// Grants `agentes.usar` to the AutonomousLawyer profile so lawyer_a owns the session.
async fn grant_agentes_usar() -> laravel::Result<()> {
    let autonomous = profile_by_name("AutonomousLawyer").await?;
    ensure_profile_permission(&autonomous, "agentes.usar").await
}

async fn seed_firm_b() -> laravel::Result<(Firm, User)> {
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
    Ok((firm_b, admin_b))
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
        ensure_profile_permission(&autonomous, key).await?;
    }

    let (firm_b, admin_b) = seed_firm_b().await?;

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

/// Inserts a connected Microsoft 365 connection for lawyer_a in firm_a, expiring in one hour.
async fn insert_ms_connection(fx: &Fixture, access_token: &str, refresh_token: &str) -> laravel::Result<()> {
    let enc_access = crypt::encrypt_string(access_token)?;
    let enc_refresh = crypt::encrypt_string(refresh_token)?;
    let future = laravel::now().timestamp() + std::time::Duration::from_secs(3600);
    db::query!(
        "INSERT INTO connector_connections (firm_id, user_id, provider, status, access_token_encrypted, refresh_token_encrypted, expires_at, scopes)
         VALUES ({fx.firm_a.id}, {fx.lawyer_a.id}, {PROVIDER_MICROSOFT_365}, {STATUS_CONNECTED}, {enc_access}, {enc_refresh}, {future}, 'Files.Read.All')"
    )
    .statement()
    .await?;
    Ok(())
}

/// POSTs a proposal action (`aprovar`, `rejeitar`) as `user`.
async fn post_proposal_action(
    app: &Application,
    user: &User,
    session_id: i64,
    proposal_id: i64,
    action: &str,
) -> TestResponse {
    app.post(format!(
        "/erp/juridico/agentes/{session_id}/propostas/{proposal_id}/{action}"
    ))
    .acting_as(user)
    .await
}

async fn create_session(fx: &Fixture, user: &User, title: &str) -> laravel::Result<AgentSession> {
    let session = create!(AgentSession {
        firm_id: fx.firm_a.id,
        user_id: user.id,
        legal_case_id: None,
        title_encrypted: title.to_string(),
    })
    .await?;
    Ok(session)
}

async fn create_run(
    fx: &Fixture,
    session: &AgentSession,
    user: &User,
    prompt: &str,
    auto_approved: bool,
) -> laravel::Result<AgentRun> {
    let run = create!(AgentRun {
        firm_id: fx.firm_a.id,
        session_id: session.id,
        user_id: user.id,
        legal_case_id: None,
        status: "running".to_string(),
        prompt_encrypted: prompt.to_string(),
        token_budget: 10_000,
        tokens_used: 0,
        plan_auto_approved: auto_approved,
    })
    .await?;
    Ok(run)
}

async fn create_subtask(run: &AgentRun, objective: &str) -> laravel::Result<AgentSubtask> {
    let subtask = create!(AgentSubtask {
        firm_id: run.firm_id,
        run_id: run.id,
        agent_type: "documentos".to_string(),
        status: "running".to_string(),
        objective_encrypted: objective.to_string(),
        steps_used: 0,
        tokens_used: 0,
    })
    .await?;
    Ok(subtask)
}

fn sample_pdf() -> Vec<u8> {
    b"%PDF-1.4\n1 0 obj\n<<>>\nendobj\ntrailer\n<<>>\n%%EOF\n".to_vec()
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

fn fake_completion(content: &str, tool_calls: Vec<ToolCall>, finish_reason: &str, request_id: &str) -> AgentCompletion {
    AgentCompletion {
        content: content.to_string(),
        tool_calls,
        citations: Vec::new(),
        usage: None,
        provider: "fake".to_string(),
        model: "fake".to_string(),
        finish_reason: Some(finish_reason.to_string()),
        request_id: Some(request_id.to_string()),
        continuation: None,
    }
}

fn search_tool_call() -> ToolCall {
    ToolCall {
        id: "tc1".to_string(),
        name: "buscar_arquivos_externos".to_string(),
        arguments: json!({ "query": "ContratoSigiloso" }),
    }
}

/// The scripted completion returned for the `step`-th LLM call of a connector agent run.
fn scripted_completion(step: usize) -> AgentCompletion {
    match step {
        0 => fake_completion(
            r#"{"subtasks":[{"agent_type":"documentos","objective":"Buscar contrato no Microsoft 365"}]}"#,
            Vec::new(),
            "stop",
            "r1",
        ),
        1 => fake_completion("", vec![search_tool_call()], "tool_calls", "r2"),
        2 => fake_completion("Encontrado metadado do arquivo externo.", Vec::new(), "stop", "r3"),
        _ => fake_completion(
            "Resumo final sobre arquivos externos encontrados.",
            Vec::new(),
            "stop",
            "r4",
        ),
    }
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
            Ok(scripted_completion(current))
        })
    }

    fn embed<'a>(&'a self, _request: &'a EmbeddingRequest) -> BoxFuture<'a, Result<Embedding, LlmError>> {
        Box::pin(async { Err(LlmError::NotConfigured) })
    }
}
