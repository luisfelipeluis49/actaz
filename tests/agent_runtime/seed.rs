//! Rows and requests shared by the panel, run-control and contact tests (#393).

use super::{ScriptedProvider, completion};
use app::models::{AgentProposal, AgentRun, AgentSession, AgentSubtask, Contact, LegalCase, User};
use app::services::agent_runtime::RuntimeLlmOverride;
use laravel::db;
use laravel::model::{create, update};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

pub(super) const BASE: &str = "/erp/juridico/agentes";

/// What a session is about.
#[derive(Clone, Copy, Default)]
pub(super) struct Links {
    pub case_id: Option<i64>,
    pub contact_id: Option<i64>,
}

/// About a contact, without a case.
pub(super) fn about(contact_id: i64) -> Links {
    Links {
        case_id: None,
        contact_id: Some(contact_id),
    }
}

pub(super) async fn seed_session(firm_id: i64, user_id: i64, links: Links) -> laravel::Result<AgentSession> {
    create!(AgentSession {
        firm_id: firm_id,
        user_id: user_id,
        legal_case_id: links.case_id,
        contact_id: links.contact_id,
        title_encrypted: "Conversa de teste".to_string(),
    })
    .await
}

/// A run of the session in the given state, inheriting its case and contact.
pub(super) async fn seed_run(session: &AgentSession, status: &str) -> laravel::Result<AgentRun> {
    let plan = json!([{ "agent_type": "processo", "objective": "Consultar o processo" }]);
    create!(AgentRun {
        firm_id: session.firm_id,
        session_id: session.id,
        user_id: session.user_id,
        legal_case_id: session.legal_case_id,
        contact_id: session.contact_id,
        status: status.to_string(),
        prompt_encrypted: "Pedido de teste".to_string(),
        plan_json_encrypted: Some(plan.to_string()),
        token_budget: 100_000,
        tokens_used: 0,
    })
    .await
}

pub(super) async fn seed_subtask(run: &AgentRun, status: &str) -> laravel::Result<AgentSubtask> {
    create!(AgentSubtask {
        firm_id: run.firm_id,
        run_id: run.id,
        agent_type: "processo".to_string(),
        status: status.to_string(),
        objective_encrypted: "Consultar o processo".to_string(),
        steps_used: 0,
        tokens_used: 0,
    })
    .await
}

/// A pending memory proposal of the run, with the subtask it needs.
pub(super) async fn seed_proposal(run: &AgentRun, title: &str) -> laravel::Result<AgentProposal> {
    let subtask = seed_subtask(run, "done").await?;
    let payload = json!({ "title": title, "content": "Conteúdo sugerido", "scope": "firm", "legal_case_id": null });
    create!(AgentProposal {
        firm_id: run.firm_id,
        session_id: run.session_id,
        run_id: run.id,
        subtask_id: subtask.id,
        legal_case_id: None::<i64>,
        agent_type: "processo".to_string(),
        kind: "propose_memory".to_string(),
        status: "pending".to_string(),
        title_encrypted: title.to_string(),
        payload_encrypted: payload.to_string(),
    })
    .await
}

/// An approved proposal of the run that created the given record.
pub(super) async fn seed_executed(run: &AgentRun, record_type: &str, record_id: i64) -> laravel::Result<AgentProposal> {
    let mut proposal = seed_proposal(run, record_type).await?;
    update!(proposal {
        status: "approved".to_string(),
        executed_record_type: Some(record_type.to_string()),
        executed_record_id: Some(record_id),
    })
    .await?;
    Ok(proposal)
}

pub(super) async fn seed_contact(firm_id: i64, name: &str) -> laravel::Result<Contact> {
    create!(Contact::factory() {
        firm_id: firm_id,
        name: name.to_string(),
        email: Some("contato.sigiloso@example.test".to_string()),
        phone: Some("+5511987654321".to_string()),
    })
    .await
}

/// A client with an active case: an erasure request only anonymizes them in part.
pub(super) async fn seed_client_with_case(firm_id: i64, name: &str) -> laravel::Result<Contact> {
    let client = create!(Contact::factory() {
        firm_id: firm_id,
        name: name.to_string(),
        email: Some("contato.sigiloso@example.test".to_string()),
        contact_type: "client",
    })
    .await?;
    create!(LegalCase::factory() { firm_id: firm_id, contact_id: Some(client.id), status: "active" }).await?;
    Ok(client)
}

/// How many conversations and runs there are.
pub(super) async fn count_runs() -> laravel::Result<(u64, u64)> {
    Ok((AgentSession::query().count().await?, AgentRun::query().count().await?))
}

/// Every SQL statement sent from here on, in lower case.
pub(super) fn record_statements() -> Arc<Mutex<Vec<String>>> {
    let statements = Arc::new(Mutex::new(Vec::new()));
    let sent = statements.clone();
    db::listen(move |query| sent.lock().unwrap().push(query.sql.to_lowercase()));
    statements
}

pub(super) fn one_step_plan() -> String {
    json!({ "subtasks": [{ "agent_type": "processo", "objective": "Consultar o processo" }] }).to_string()
}

/// Installs a provider that answers the first `plans` calls with a one-step plan and then with a default text.
pub(super) fn install_planner(app: &Application, plans: usize) -> Arc<ScriptedProvider> {
    let plan = one_step_plan();
    let provider = Arc::new(ScriptedProvider::new(
        (0..plans).map(|_| completion(&plan, vec![], 10, "plan")),
    ));
    app.swap(RuntimeLlmOverride(Some(provider.clone())));
    provider
}

/// How the interface asks: the shell panel wants JSON, an Inertia page follows redirects.
#[derive(Clone, Copy)]
pub(super) enum Asks {
    Json,
    Page,
}

/// Sends `body` with `method` as the panel or as an Inertia page would.
pub(super) async fn send(
    app: &Application,
    user: &User,
    (method, path): (&str, &str),
    body: Value,
    asks: Asks,
) -> TestResponse {
    let request = match method {
        "PUT" => app.put(path),
        _ => app.post(path),
    };
    let request = request.json(body).acting_as(user);
    let request = match asks {
        Asks::Json => request,
        Asks::Page => request
            .from(BASE)
            .header("x-inertia", "true")
            .header("x-inertia-version", crate::common::inertia::asset_version(app).await)
            .header("accept", "text/html, application/xhtml+xml"),
    };
    Box::pin(request.into_future()).await
}

/// Sends a prompt to `path`, which starts a conversation or continues one.
pub(super) async fn ask(app: &Application, user: &User, path: &str, prompt: &str, asks: Asks) -> TestResponse {
    send(app, user, ("POST", path), json!({ "prompt": prompt }), asks).await
}

pub(super) async fn get_json(app: &Application, user: &User, path: &str) -> TestResponse {
    let request = app.get(path).acting_as(user).header("accept", "application/json");
    Box::pin(request.into_future()).await
}

/// The panel as the user sees it.
pub(super) async fn panel(app: &Application, user: &User) -> Value {
    let response = get_json(app, user, &format!("{BASE}/painel")).await;
    response.assert_ok().assert_header("cache-control", "private, no-store");
    response.json()
}

pub(super) fn run_ids(panel: &Value) -> Vec<i64> {
    let runs = panel["runs"].as_array().expect("runs");
    runs.iter().map(|run| run["id"].as_i64().expect("run id")).collect()
}
