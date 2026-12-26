use crate::common::encrypted::text;
use std::collections::VecDeque;
use std::sync::Mutex;

use app::models::{AgentRun, AgentSession, AgentSubtask, FederalNorm, FederalNormArticle, User};
use app::services::agent_runtime::tools::{ToolExecutionOutput, execute_tool};
use app::services::agent_runtime::{
    RuntimeBudgets, StoredCitations, SubagentType, execute_run_with_budgets, find_fabricated_citations,
};
use app::services::agents::{
    AgentCompletion, BoxFuture, CompletionRequest, Embedding, EmbeddingRequest, LlmError, LlmProvider, TokenUsage,
    ToolCall,
};
use app::services::federal_legislation::{FixtureLegislationSource, sync_from_source};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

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

async fn seed_running_subtask(
    firm_id: i64,
    user_id: i64,
    agent_type: SubagentType,
) -> laravel::Result<(AgentRun, AgentSubtask)> {
    let session = create!(AgentSession {
        firm_id,
        user_id,
        legal_case_id: None,
        title_encrypted: "Consulta legislação federal".to_string(),
    })
    .await?;
    let run = create!(AgentRun {
        firm_id,
        session_id: session.id,
        user_id,
        legal_case_id: None,
        status: "running".to_string(),
        prompt_encrypted: "Consultar legislação federal".to_string(),
        token_budget: 10_000,
        tokens_used: 0,
    })
    .await?;
    let subtask = create!(AgentSubtask {
        firm_id,
        run_id: run.id,
        agent_type: agent_type.as_str().to_string(),
        objective_encrypted: "Consultar artigo federal".to_string(),
        status: "running".to_string(),
        steps_used: 0,
        tokens_used: 0,
    })
    .await?;
    Ok((run, subtask))
}

async fn run_prazos_tool(
    admin: &User,
    firm_id: i64,
    run_id: i64,
    subtask_id: i64,
    name: &str,
    arguments: Value,
) -> laravel::Result<ToolExecutionOutput> {
    let provider = ScriptedProvider::new([]);
    let call = ToolCall {
        id: "t".to_string(),
        name: name.to_string(),
        arguments,
    };
    execute_tool(
        admin,
        firm_id,
        run_id,
        subtask_id,
        SubagentType::Prazos,
        None,
        &provider,
        "embed-fake",
        &call,
    )
    .await
}

#[test]
fn fabricated_citation_detector_checks_norma_and_artigo_prefixes() {
    let valid = vec!["artigo:10".to_string(), "norma:2".to_string()];
    let answer = "Conforme [norma:2], [artigo:10], mas veja [artigo:999999] e [norma:888888].";
    let fabricated = find_fabricated_citations(answer, &valid);
    assert_eq!(
        fabricated,
        vec!["artigo:999999".to_string(), "norma:888888".to_string()]
    );

    let tricky = "Veja [ Artigo : 999 ] e [[NORMA:888]] com espaços e colchetes aninhados.";
    let tricky_fabricated = find_fabricated_citations(tricky, &valid);
    assert_eq!(
        tricky_fabricated,
        vec!["artigo:999".to_string(), "norma:888".to_string()]
    );
}

#[laravel::test]
async fn ler_artigo_returns_exact_subitems_and_citations(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin().await?;
    sync_from_source(&FixtureLegislationSource::curated())
        .await
        .expect("seed");
    let (run, sub) = seed_running_subtask(firm.id, admin.id, SubagentType::Prazos).await?;

    let args = json!({ "norm": "Lei 13.709/2018", "article": "Art. 33", "inciso": "II", "alinea": "b" });
    let out = run_prazos_tool(&admin, firm.id, run.id, sub.id, "ler_artigo", args).await?;
    assert_eq!(out.result["found"], true);
    assert!(
        out.result["matched_excerpt"]
            .as_str()
            .unwrap()
            .contains("cláusulas-padrão")
    );
    assert!(out.result["citation"].as_str().unwrap().contains("20/12/2026"));
    assert!(out.citations[0].ref_key.starts_with("artigo:"));
    assert!(
        out.citations[0]
            .source_url
            .as_deref()
            .unwrap()
            .starts_with("https://www.planalto.gov.br/")
    );
    Ok(())
}

#[laravel::test]
async fn ler_artigo_surfaces_redacao_and_revocation_warnings(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin().await?;
    sync_from_source(&FixtureLegislationSource::curated())
        .await
        .expect("seed");
    let (run, sub) = seed_running_subtask(firm.id, admin.id, SubagentType::Prazos).await?;

    let eoab_args = json!({ "norm": "EOAB", "article": "22", "paragraph": "§ 2º" });
    let eoab = run_prazos_tool(&admin, firm.id, run.id, sub.id, "ler_artigo", eoab_args).await?;
    assert!(
        eoab.citations[0]
            .validity_warning
            .as_deref()
            .unwrap_or("")
            .contains("Lei nº 14.365/2022")
    );

    let rev_args = json!({ "norm": "CC/2002", "article": "Art. 1.195" });
    let rev = run_prazos_tool(&admin, firm.id, run.id, sub.id, "ler_artigo", rev_args).await?;
    assert_eq!(rev.result["revoked"], true);
    assert_eq!(rev.citations[0].validity_status.as_deref(), Some("revogada"));
    assert!(
        rev.citations[0]
            .validity_warning
            .as_deref()
            .unwrap_or("")
            .contains("revogado")
    );
    Ok(())
}

#[laravel::test]
async fn legislation_tools_return_not_found_without_guessing(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin().await?;
    sync_from_source(&FixtureLegislationSource::curated())
        .await
        .expect("seed");
    let (run, sub) = seed_running_subtask(firm.id, admin.id, SubagentType::Prazos).await?;

    for args in [
        json!({ "norm": "Lei 99.999/2099", "article": "1" }),
        json!({ "norm": "CPC/2015", "article": "9999" }),
        json!({ "norm": "LGPD", "article": "18", "inciso": "XC" }),
    ] {
        let miss = run_prazos_tool(&admin, firm.id, run.id, sub.id, "ler_artigo", args).await?;
        assert_eq!(miss.outcome, "ok");
        assert_eq!(miss.result["found"], false);
        assert!(miss.result["message"].as_str().unwrap().contains("não encontrado"));
        assert!(miss.citations.is_empty());
    }
    Ok(())
}

#[laravel::test]
async fn legislation_tools_reject_queries_with_client_pii(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin().await?;
    sync_from_source(&FixtureLegislationSource::curated())
        .await
        .expect("seed");
    let (run, sub) = seed_running_subtask(firm.id, admin.id, SubagentType::Prazos).await?;

    let cpf_args = json!({ "query": "LGPD cliente CPF 52998224725" });
    let pii_cpf = run_prazos_tool(&admin, firm.id, run.id, sub.id, "buscar_norma", cpf_args).await?;
    assert_eq!(pii_cpf.outcome, "error");
    assert!(
        pii_cpf.result["error"]
            .as_str()
            .unwrap()
            .contains("nunca dados pessoais")
    );

    let cnj_args = json!({ "norm": "0001234-71.2024.8.26.0100", "article": "219" });
    let pii_cnj = run_prazos_tool(&admin, firm.id, run.id, sub.id, "ler_artigo", cnj_args).await?;
    assert_eq!(pii_cnj.outcome, "error");
    assert!(
        pii_cnj.result["error"]
            .as_str()
            .unwrap()
            .contains("nunca dados pessoais")
    );
    Ok(())
}

fn build_scripted_cpc_provider(art219_id: i64) -> ScriptedProvider {
    let plan = json!({
        "subtasks": [{ "agent_type": "prazos", "objective": "Consultar o Art. 219 do CPC/2015." }]
    })
    .to_string();
    let call = ToolCall {
        id: "call_leg_1".to_string(),
        name: "ler_artigo".to_string(),
        arguments: json!({ "norm": "CPC/2015", "article": "219" }),
    };
    let sub_reply = format!("O prazo em dias computa somente dias úteis [artigo:{art219_id}].");
    let synth = format!(
        "Nos termos do Art. 219 do CPC/2015 [artigo:{art219_id}], computam-se apenas dias úteis. \
         Referências inventadas: [artigo:999999] e [norma:888888]."
    );
    ScriptedProvider::new([
        completion(&plan, vec![], "req-plan"),
        completion("", vec![call], "req-tool"),
        completion(&sub_reply, vec![], "req-sub-done"),
        completion(&synth, vec![], "req-synth"),
    ])
}

async fn find_cpc_art219_id() -> laravel::Result<i64> {
    let cpc = FederalNorm::query()
        .filter(FederalNorm::code.eq("CPC/2015"))
        .first_or_fail()
        .await?;
    let art = FederalNormArticle::query()
        .filter(FederalNormArticle::federal_norm_id.eq(cpc.id))
        .filter(FederalNormArticle::article_key.eq("219"))
        .first_or_fail()
        .await?;
    Ok(art.id)
}

async fn seed_queued_legislation_run(firm_id: i64, user_id: i64) -> laravel::Result<AgentRun> {
    let session = create!(AgentSession {
        firm_id,
        user_id,
        legal_case_id: None,
        title_encrypted: "Regra de contagem de prazo".to_string(),
    })
    .await?;
    create!(AgentRun {
        firm_id,
        session_id: session.id,
        user_id,
        legal_case_id: None,
        status: "queued".to_string(),
        prompt_encrypted: "Como se contam os prazos processuais em dias?".to_string(),
        token_budget: 20_000,
        tokens_used: 0,
    })
    .await
}

#[laravel::test]
async fn scripted_agent_run_cites_artigo_and_flags_fabricated_norma_and_artigo(_: Application) -> laravel::Result<()> {
    let (mut firm, admin, _) = setup_firm_and_admin().await?;
    enable_erp_ai(&mut firm).await?;
    sync_from_source(&FixtureLegislationSource::curated())
        .await
        .expect("seed");
    let art219_id = find_cpc_art219_id().await?;
    let run = seed_queued_legislation_run(firm.id, admin.id).await?;

    let provider = build_scripted_cpc_provider(art219_id);
    let finished = execute_run_with_budgets(&provider, &admin, run, RuntimeBudgets::default()).await?;
    assert_eq!(finished.status, "completed");

    let stored: StoredCitations =
        serde_json::from_str(text(&finished.citations_json_encrypted)).expect("stored citations json");
    assert_eq!(stored.citations.len(), 1);
    assert_eq!(stored.citations[0].ref_key, format!("artigo:{art219_id}"));
    assert_eq!(
        stored.fabricated_citations,
        vec!["artigo:999999".to_string(), "norma:888888".to_string()]
    );
    Ok(())
}
