//! Citation verification for listing tools that return open cases and titles (#418).

use super::{completion, enable_erp_ai, has_tool_result, setup_firm_and_admin, system_prompt};
use crate::common::encrypted::text;
use crate::common::finance::{category, member_id};
use app::models::{AgentRun, AgentSession, Deadline, LegalCase, User};
use app::services::agent_runtime::{RuntimeBudgets, StoredCitations, execute_run_with_budgets};
use app::services::agents::{
    AgentCompletion, AgentTurn, BoxFuture, CompletionRequest, Embedding, EmbeddingRequest, LlmError, LlmProvider,
    MessageRole, ToolCall,
};
use app::services::finance::{NewTitle, create_titles};
use app::support::local_time::local_today;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use std::sync::Mutex;

struct WeeklyDueProvider {
    case_id: i64,
    deadline_id: i64,
    title_id: i64,
    synth_user_prompt: Mutex<String>,
}

impl WeeklyDueProvider {
    fn reply(&self, request: &CompletionRequest) -> Result<AgentCompletion, LlmError> {
        let sys = system_prompt(request);
        if sys.contains("orquestrador") {
            let plan = json!({
                "subtasks": [
                    { "agent_type": "prazos", "objective": "Listar prazos da semana" },
                    { "agent_type": "financeiro", "objective": "Listar títulos em aberto" }
                ]
            });
            return completion(&plan.to_string(), vec![], 10, "w-orch");
        }
        if sys.contains("especializado em Prazos") {
            return self.subagent_reply(request, "listar_prazos_abertos", json!({ "days": 7 }), "prazo");
        }
        if sys.contains("especializado Financeiro") {
            return self.subagent_reply(
                request,
                "listar_titulos_abertos",
                json!({ "kind": "receber" }),
                "titulo",
            );
        }
        self.record_synth_prompt(request);
        let answer = format!(
            "### Prazos\n- Contestação [prazo:{}] do [processo:{}]\n- Título [título:{}] e inventado [financeiro:999999].",
            self.deadline_id, self.case_id, self.title_id
        );
        completion(&answer, vec![], 20, "w-synth")
    }

    fn record_synth_prompt(&self, request: &CompletionRequest) {
        let user_msg = request.turns.iter().find_map(|turn| match turn {
            AgentTurn::Message(msg) if msg.role == MessageRole::User => Some(msg.content.clone()),
            _ => None,
        });
        if let Some(text) = user_msg {
            *self.synth_user_prompt.lock().unwrap() = text;
        }
    }

    fn subagent_reply(
        &self,
        request: &CompletionRequest,
        tool: &str,
        arguments: Value,
        kind: &str,
    ) -> Result<AgentCompletion, LlmError> {
        if !has_tool_result(request) {
            let call = ToolCall {
                id: format!("call-{kind}"),
                name: tool.to_string(),
                arguments,
            };
            return completion("", vec![call], 10, "w-call");
        }
        completion("ok", vec![], 10, "w-done")
    }
}

impl LlmProvider for WeeklyDueProvider {
    fn complete<'a>(&'a self, request: &'a CompletionRequest) -> BoxFuture<'a, Result<AgentCompletion, LlmError>> {
        Box::pin(async move { self.reply(request) })
    }

    fn embed<'a>(&'a self, _request: &'a EmbeddingRequest) -> BoxFuture<'a, Result<Embedding, LlmError>> {
        Box::pin(async { Err(LlmError::NotConfigured) })
    }
}

async fn seed_weekly_records(firm_id: i64, admin: &User) -> laravel::Result<(i64, i64, i64)> {
    let case_row = create!(LegalCase::factory() {
        firm_id: firm_id,
        title: "Ação de Cobrança".to_string(),
        responsible_user_id: Some(admin.id),
    })
    .await?;
    let today = local_today()?;
    let deadline = create!(Deadline::factory() {
        firm_id: firm_id,
        legal_case_id: case_row.id,
        title: "Contestação".to_string(),
        soft_deadline: today,
        fatal_deadline: today,
    })
    .await?;
    let due = today.to_string();
    let competence_month = format!("{:04}-{:02}-01", today.year(), today.month());
    let title_id = create_titles(
        firm_id,
        NewTitle {
            kind: "receber",
            category_id: category(firm_id, "honorarios_contratuais").await?,
            default_account_id: None,
            contact_id: None,
            legal_case_id: Some(case_row.id),
            description: "Honorários",
            document_number: None,
            issued_on: &due,
            due_on: &due,
            competence_month: &competence_month,
            amount_cents: 100_000,
            installments: 1,
            created_by: member_id(firm_id, admin.id).await?,
            audit_user_id: admin.id,
        },
    )
    .await?[0];
    Ok((case_row.id, deadline.id, title_id))
}

fn assert_verified_and_fabricated(finished: &AgentRun, case_id: i64, deadline_id: i64, title_id: i64) {
    let stored: StoredCitations = serde_json::from_str(text(&finished.citations_json_encrypted)).unwrap();
    let keys: Vec<&str> = stored.citations.iter().map(|c| c.ref_key.as_str()).collect();
    assert!(keys.contains(&format!("processo:{case_id}").as_str()));
    assert!(keys.contains(&format!("prazo:{deadline_id}").as_str()));
    assert!(keys.contains(&format!("titulo:{title_id}").as_str()));
    assert_eq!(stored.fabricated_citations, vec!["financeiro:999999".to_string()]);
}

async fn create_unlinked_run(firm_id: i64, user_id: i64) -> laravel::Result<(AgentSession, AgentRun)> {
    let session = create!(AgentSession {
        firm_id: firm_id,
        user_id: user_id,
        legal_case_id: None::<i64>,
        title_encrypted: "O que vence esta semana?".to_string(),
    })
    .await?;
    let run = create!(AgentRun {
        firm_id: firm_id,
        session_id: session.id,
        user_id: user_id,
        legal_case_id: None::<i64>,
        status: "queued".to_string(),
        prompt_encrypted: "O que vence esta semana?".to_string(),
        token_budget: 50_000,
        tokens_used: 0,
    })
    .await?;
    Ok((session, run))
}

#[laravel::test]
async fn listing_tools_cite_open_cases_and_canonicalize_accented_refs(app: Application) -> laravel::Result<()> {
    let (mut firm, admin, _) = setup_firm_and_admin().await?;
    enable_erp_ai(&mut firm, &admin).await?;
    let (case_id, deadline_id, title_id) = seed_weekly_records(firm.id, &admin).await?;
    let (session, run) = create_unlinked_run(firm.id, admin.id).await?;
    let provider = WeeklyDueProvider {
        case_id,
        deadline_id,
        title_id,
        synth_user_prompt: Mutex::new(String::new()),
    };
    let finished = execute_run_with_budgets(&provider, &admin, run, RuntimeBudgets::default()).await?;
    assert_eq!(finished.status, "completed");

    let synth_prompt = provider.synth_user_prompt.lock().unwrap().clone();
    assert!(!synth_prompt.contains("[financeiro #"));
    assert!(synth_prompt.contains(&format!("[processo:{case_id}]")));
    assert!(synth_prompt.contains(&format!("[titulo:{title_id}]")));
    assert_verified_and_fabricated(&finished, case_id, deadline_id, title_id);

    let url = format!(
        "/erp/juridico/agentes/{}/runs/{}/auditoria.json",
        session.id, finished.id
    );
    let audit = app.get(&url).acting_as(&admin).await;
    audit.assert_status(200);
    let json_val: Value = serde_json::from_str(&audit.text()).expect("valid json");
    assert_eq!(json_val["fabricated_citations"], json!(["financeiro:999999"]));
    Ok(())
}
