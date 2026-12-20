use std::collections::VecDeque;
use std::sync::Mutex;

use app::models::{AgentRun, AgentSession, AgentSubtask, LegalAuthority};
use app::services::agent_runtime::tools::execute_tool;
use app::services::agent_runtime::{
    RuntimeBudgets, StoredCitations, SubagentType, execute_run_with_budgets, find_fabricated_citations,
};
use app::services::agents::{
    AgentCompletion, BoxFuture, CompletionRequest, Embedding, EmbeddingRequest, LlmError, LlmProvider, TokenUsage,
    ToolCall,
};
use app::services::legal_authorities::{FixtureAuthoritySource, sync_from_source};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

use crate::common::agents::setup_firm_and_admin;

use super::enable_erp_ai;

struct ScriptedProvider {
    replies: Mutex<VecDeque<Result<AgentCompletion, LlmError>>>,
}

impl ScriptedProvider {
    fn new(items: impl IntoIterator<Item = Result<AgentCompletion, LlmError>>) -> Self {
        Self {
            replies: Mutex::new(items.into_iter().collect()),
        }
    }
}

impl LlmProvider for ScriptedProvider {
    fn complete<'a>(&'a self, _request: &'a CompletionRequest) -> BoxFuture<'a, Result<AgentCompletion, LlmError>> {
        let next = self
            .replies
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or(Err(LlmError::NotConfigured));
        Box::pin(async move { next })
    }

    fn embed<'a>(&'a self, _request: &'a EmbeddingRequest) -> BoxFuture<'a, Result<Embedding, LlmError>> {
        Box::pin(async { Err(LlmError::NotConfigured) })
    }
}

fn completion(content: &str, tool_calls: Vec<ToolCall>, id: &str) -> Result<AgentCompletion, LlmError> {
    Ok(AgentCompletion {
        content: content.to_string(),
        provider: "fake".to_string(),
        model: "fake-balanced-v1".to_string(),
        tool_calls,
        citations: Vec::new(),
        finish_reason: Some("completed".to_string()),
        usage: Some(TokenUsage {
            input_tokens: Some(15),
            output_tokens: Some(15),
            thought_tokens: None,
            total_tokens: Some(30),
        }),
        request_id: Some(id.to_string()),
        continuation: None,
    })
}

#[test]
fn fabricated_citation_detector_checks_autoridade_prefix() {
    let valid = vec!["autoridade:42".to_string()];
    let answer = "Conforme [autoridade:42] e a suposta [autoridade:999999].";
    let fabricated = find_fabricated_citations(answer, &valid);
    assert_eq!(fabricated, vec!["autoridade:999999".to_string()]);
}

async fn seed_running_subtask(firm_id: i64, user_id: i64) -> laravel::Result<(AgentRun, AgentSubtask)> {
    let session = create!(AgentSession {
        firm_id,
        user_id,
        legal_case_id: None,
        title_encrypted: "Consulta súmulas".to_string(),
    })
    .await?;
    let run = create!(AgentRun {
        firm_id,
        session_id: session.id,
        user_id,
        legal_case_id: None,
        status: "running".to_string(),
        prompt_encrypted: "Pesquise súmulas".to_string(),
        token_budget: 10_000,
        tokens_used: 0,
    })
    .await?;
    let subtask = create!(AgentSubtask {
        firm_id,
        run_id: run.id,
        agent_type: "processo".to_string(),
        status: "running".to_string(),
        objective_encrypted: "Consultar jurisprudência".to_string(),
        steps_used: 0,
        tokens_used: 0,
    })
    .await?;
    Ok((run, subtask))
}

#[laravel::test]
async fn agent_tool_returns_provenance_warnings_and_handles_empty_results(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin().await?;
    sync_from_source(&FixtureAuthoritySource::curated())
        .await
        .expect("seed curated");
    let (run, subtask) = seed_running_subtask(firm.id, admin.id).await?;
    let provider = ScriptedProvider::new([]);

    let call = ToolCall {
        id: "call-1".to_string(),
        name: "buscar_autoridade_juridica".to_string(),
        arguments: json!({ "query": "Súmula 479", "court": "STJ" }),
    };
    let output = execute_tool(
        &admin,
        firm.id,
        run.id,
        subtask.id,
        SubagentType::Processo,
        None,
        &provider,
        "text-embedding-004",
        &call,
    )
    .await?;
    assert_eq!(output.outcome, "ok");
    assert_eq!(output.result["found"], true);
    assert_sumula_479_citation(&output.citations[0]);

    assert_empty_authority_search(&admin, firm.id, run.id, subtask.id, &provider).await
}

fn assert_sumula_479_citation(first: &app::services::agent_runtime::ToolCitation) {
    assert!(first.ref_key.starts_with("autoridade:"));
    assert_eq!(first.kind, "legal_authority");
    assert_eq!(first.href, format!("/erp/juridico/autoridades/{}", first.id));
    assert!(
        first
            .source_url
            .as_deref()
            .unwrap_or("")
            .starts_with("https://scon.stj.jus.br")
    );
    assert!(first.retrieved_at.is_some());
    assert_eq!(first.validity_status.as_deref(), Some("nao_verificada"));
    assert!(first.validity_warning.is_some());
}

async fn assert_empty_authority_search(
    admin: &app::models::User,
    firm_id: i64,
    run_id: i64,
    subtask_id: i64,
    provider: &ScriptedProvider,
) -> laravel::Result<()> {
    let empty_call = ToolCall {
        id: "call-2".to_string(),
        name: "buscar_autoridade_juridica".to_string(),
        arguments: json!({ "query": "termo_inexistente_xyz_98765" }),
    };
    let empty_out = execute_tool(
        admin,
        firm_id,
        run_id,
        subtask_id,
        SubagentType::Documentos,
        None,
        provider,
        "text-embedding-004",
        &empty_call,
    )
    .await?;
    assert_eq!(empty_out.outcome, "ok");
    assert_eq!(empty_out.result["found"], false);
    assert!(empty_out.citations.is_empty());
    Ok(())
}

async fn seed_queued_authority_run(firm_id: i64, user_id: i64) -> laravel::Result<(AgentSession, AgentRun)> {
    let session = create!(AgentSession {
        firm_id,
        user_id,
        legal_case_id: None,
        title_encrypted: "Fraude bancária".to_string(),
    })
    .await?;
    let run = create!(AgentRun {
        firm_id,
        session_id: session.id,
        user_id,
        legal_case_id: None,
        status: "queued".to_string(),
        prompt_encrypted: "Qual súmula do STJ trata de fraude bancária?".to_string(),
        token_budget: 20_000,
        tokens_used: 0,
    })
    .await?;
    Ok((session, run))
}

#[laravel::test]
async fn scripted_agent_run_persists_authority_citations_and_flags_fabricated_ones(
    app: Application,
) -> laravel::Result<()> {
    let (mut firm, admin, _) = setup_firm_and_admin().await?;
    enable_erp_ai(&mut firm).await?;
    sync_from_source(&FixtureAuthoritySource::curated())
        .await
        .expect("seed curated");
    let sumula = LegalAuthority::query()
        .filter(LegalAuthority::identifier.eq("Súmula 479"))
        .first_or_fail()
        .await?;
    let (session, run) = seed_queued_authority_run(firm.id, admin.id).await?;

    let provider = build_authority_script(sumula.id);
    let finished = execute_run_with_budgets(&provider, &admin, run, RuntimeBudgets::default()).await?;
    assert_eq!(finished.status, "completed");

    let stored: StoredCitations =
        serde_json::from_str(finished.citations_json_encrypted.as_ref().unwrap().as_str()).unwrap();
    assert_eq!(stored.citations.len(), 1);
    assert_eq!(stored.citations[0].ref_key, format!("autoridade:{}", sumula.id));
    assert_eq!(stored.citations[0].validity_status.as_deref(), Some("nao_verificada"));
    assert!(stored.citations[0].validity_warning.is_some());
    assert_eq!(stored.fabricated_citations, vec!["autoridade:999999".to_string()]);

    assert_session_and_audit_views(&app, &admin, session.id, sumula.id).await
}

async fn assert_session_and_audit_views(
    app: &Application,
    admin: &app::models::User,
    session_id: i64,
    sumula_id: i64,
) -> laravel::Result<()> {
    let session_res = app
        .get(format!("/erp/juridico/agentes/{session_id}"))
        .acting_as(admin)
        .await;
    session_res.assert_status(200);
    let session_body = session_res.text().to_owned();
    assert!(session_body.contains(&format!("autoridade:{sumula_id}")));
    assert!(session_body.contains("validity_warning"));

    let audit_res = app
        .get(format!("/erp/juridico/agentes/{session_id}/auditoria"))
        .acting_as(admin)
        .await;
    audit_res.assert_status(200);
    let audit_body = audit_res.text().to_owned();
    assert!(audit_body.contains(&format!("autoridade:{sumula_id}")));
    assert!(audit_body.contains("autoridade:999999"));
    assert!(audit_body.contains("validity_status"));
    Ok(())
}

fn build_authority_script(sumula_id: i64) -> ScriptedProvider {
    let tool_call = ToolCall {
        id: "auth-call-1".to_string(),
        name: "buscar_autoridade_juridica".to_string(),
        arguments: json!({ "query": "fraude bancária fortuito interno", "court": "STJ" }),
    };
    ScriptedProvider::new([
        completion(
            &json!({ "subtasks": [{ "agent_type": "processo", "objective": "Buscar súmula sobre fraude bancária" }] })
                .to_string(),
            vec![],
            "orch-1",
        ),
        completion("", vec![tool_call], "sub-1"),
        completion(
            &format!("Encontrada a Súmula 479 do STJ [autoridade:{sumula_id}]."),
            vec![],
            "sub-2",
        ),
        completion(
            &format!("Aplica-se a Súmula 479 do STJ [autoridade:{sumula_id}]. Também citada [autoridade:999999]."),
            vec![],
            "synth-1",
        ),
    ])
}
