use super::{ScriptedProvider, app_with_gemini, case_tool_call, completion, enable_erp_ai, setup_firm_and_admin};
use crate::common::encrypted::text;
use app::models::{
    AgentMessageRecord, AgentProposal, AgentRun, AgentSession, AgentSubtask, AgentToolCall, AgentToolCallCase,
    FirmMemory, LegalCase, User,
};
use app::services::agent_runtime::tools::execute_tool;
use app::services::agent_runtime::{RuntimeBudgets, SubagentType, execute_run_with_budgets};
use app::services::agents::{FakeLlmProvider, ToolCall};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::civil;

/// A completed run of a general session (`legal_case_id = None`) with the given texts.
async fn seed_general_run(
    (firm_id, user_id): (i64, i64),
    (session_title, prompt, answer): (&str, &str, Option<String>),
    tokens_used: i64,
) -> laravel::Result<(AgentSession, AgentRun)> {
    let session = create!(AgentSession {
        firm_id: firm_id,
        user_id: user_id,
        legal_case_id: None,
        title_encrypted: session_title.to_string(),
    })
    .await?;
    let run = create!(AgentRun {
        firm_id: firm_id,
        session_id: session.id,
        user_id: user_id,
        legal_case_id: None,
        status: "completed".to_string(),
        prompt_encrypted: prompt.to_string(),
        answer_encrypted: answer,
        token_budget: 10_000,
        tokens_used: tokens_used,
    })
    .await?;
    Ok((session, run))
}

async fn seed_done_subtask(
    firm_id: i64,
    run_id: i64,
    objective: &str,
    output: Option<String>,
) -> laravel::Result<AgentSubtask> {
    create!(AgentSubtask {
        firm_id: firm_id,
        run_id: run_id,
        agent_type: "processo".to_string(),
        status: "done".to_string(),
        objective_encrypted: objective.to_string(),
        output_encrypted: output,
        steps_used: 1,
        tokens_used: 10,
    })
    .await
}

/// The `processo` agent reads the case summary, which links the run to the case.
pub(super) async fn read_case_summary(
    admin: &User,
    (firm_id, run_id, subtask_id): (i64, i64, i64),
    case_id: i64,
    call_id: &str,
) -> laravel::Result<()> {
    execute_tool(
        admin,
        firm_id,
        run_id,
        subtask_id,
        SubagentType::Processo,
        None,
        &FakeLlmProvider,
        "gemini-embedding-001",
        &case_tool_call(call_id, "get_case_summary", case_id),
    )
    .await?;
    Ok(())
}

/// Sealing a case scrubs an unlinked run (`legal_case_id = None`) that touched it via tool call.
async fn assert_sealing_scrubs_unlinked_run(firm_id: i64, admin: &User) -> laravel::Result<()> {
    let mut case_to_seal = create!(LegalCase::factory() {
        firm_id: firm_id,
        title: "Processo Para Sigilo Posterior",
        responsible_user_id: Some(admin.id),
    })
    .await?;
    let texts = (
        "Sessão geral sem processo vinculado",
        "Resuma o processo citado",
        Some(format!("Resumo [processo:{}]", case_to_seal.id)),
    );
    let (unlinked_session, unlinked_run) = seed_general_run((firm_id, admin.id), texts, 30).await?;
    let unlinked_subtask = seed_done_subtask(
        firm_id,
        unlinked_run.id,
        "Consultar processo",
        Some("Dados do processo".to_string()),
    )
    .await?;
    let unlinked_msg = create!(AgentMessageRecord {
        firm_id: firm_id,
        session_id: unlinked_session.id,
        run_id: unlinked_run.id,
        subtask_id: Some(unlinked_subtask.id),
        role: "subagent".to_string(),
        content_encrypted: "Conteúdo antes do sigilo".to_string(),
        created_at: laravel::now().timestamp(),
    })
    .await?;
    let ids = (firm_id, unlinked_run.id, unlinked_subtask.id);
    read_case_summary(admin, ids, case_to_seal.id, "seal-tc-1").await?;
    assert_tool_call_case_link_is_append_only(unlinked_run.id, case_to_seal.id).await?;

    let text_before_seal = case_to_seal.text();
    case_to_seal.write_text(text_before_seal, true).await?;

    assert_sealed_rows(unlinked_session.id, unlinked_run.id, unlinked_msg.id).await?;
    assert_single_tool_call_scrubbed(unlinked_run.id).await
}

async fn assert_sealed_rows(session_id: i64, run_id: i64, msg_id: i64) -> laravel::Result<()> {
    let sealed_run = AgentRun::find_or_fail(run_id).await?;
    assert_eq!(text(&sealed_run.prompt_encrypted), "[sigiloso]");
    assert!(sealed_run.answer_encrypted.is_none());
    let sealed_msg = AgentMessageRecord::find_or_fail(msg_id).await?;
    assert_eq!(text(&sealed_msg.content_encrypted), "[sigiloso]");
    let sealed_session = AgentSession::find_or_fail(session_id).await?;
    assert_eq!(text(&sealed_session.title_encrypted), "[sigiloso]");
    Ok(())
}

async fn assert_tool_call_case_link_is_append_only(run_id: i64, case_id: i64) -> laravel::Result<()> {
    let linked_rows = AgentToolCallCase::query()
        .filter(AgentToolCallCase::run_id.eq(run_id) & AgentToolCallCase::legal_case_id.eq(case_id))
        .get()
        .await?;
    assert_eq!(linked_rows.len(), 1);

    let plain_update_case_link =
        db::query!("UPDATE agent_tool_call_cases SET legal_case_id = {case_id} WHERE run_id = {run_id}")
            .update()
            .await;
    assert!(
        plain_update_case_link.is_err(),
        "agent_tool_call_cases must reject plain UPDATE via append-only trigger"
    );
    Ok(())
}

async fn assert_single_tool_call_scrubbed(run_id: i64) -> laravel::Result<()> {
    let tool_calls = AgentToolCall::query()
        .filter(AgentToolCall::run_id.eq(run_id))
        .get()
        .await?;
    assert_eq!(tool_calls.len(), 1);
    assert!(tool_calls[0].result_encrypted.is_none());
    Ok(())
}

/// Case erasure (`retention::purge_case`) also scrubs unlinked runs that touched the case via tool calls.
async fn assert_purge_scrubs_unlinked_run(firm_id: i64, admin: &User) -> laravel::Result<()> {
    let archived_case = create!(LegalCase::factory() {
        firm_id: firm_id,
        title: "Processo Arquivado Para Eliminação",
        status: "archived",
        closed_on: Some(civil::date(2019, 1, 10)),
        responsible_user_id: Some(admin.id),
    })
    .await?;
    let texts = (
        "Sessão geral que tocou processo arquivado",
        "Prompt do processo arquivado",
        Some("Resposta do processo arquivado".to_string()),
    );
    let (_, erase_run) = seed_general_run((firm_id, admin.id), texts, 25).await?;
    let erase_subtask = seed_done_subtask(firm_id, erase_run.id, "Ler arquivado", None).await?;
    read_case_summary(
        admin,
        (firm_id, erase_run.id, erase_subtask.id),
        archived_case.id,
        "erase-tc-1",
    )
    .await?;

    app::services::retention::purge_case(civil::date(2026, 12, 5), &archived_case).await?;

    let purged_run = AgentRun::find_or_fail(erase_run.id).await?;
    assert_eq!(text(&purged_run.prompt_encrypted), "[eliminado]");
    assert!(purged_run.answer_encrypted.is_none());
    assert_single_tool_call_scrubbed(erase_run.id).await
}

#[laravel::test]
async fn erasure_and_sealing_scrub_runs_that_touched_case_via_tool_calls(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin().await?;
    assert_sealing_scrubs_unlinked_run(firm.id, &admin).await?;
    assert_purge_scrubs_unlinked_run(firm.id, &admin).await
}

async fn seed_pending_proposal(
    firm_id: i64,
    (session, run, subtask): (&AgentSession, &AgentRun, &AgentSubtask),
    case_id: i64,
) -> laravel::Result<AgentProposal> {
    create!(AgentProposal {
        firm_id: firm_id,
        session_id: session.id,
        run_id: run.id,
        subtask_id: subtask.id,
        legal_case_id: Some(case_id),
        agent_type: "processo".to_string(),
        kind: "create_task".to_string(),
        status: "pending".to_string(),
        title_encrypted: "Título sensível do caso".to_string(),
        payload_encrypted: "{\"title\":\"Dados pessoais\"}".to_string(),
        created_at: laravel::now().timestamp(),
        updated_at: laravel::now().timestamp(),
    })
    .await
}

#[laravel::test(app = app_with_gemini)]
async fn case_erasure_scrubs_proposals_linked_directly_to_case_in_general_session(
    _: Application,
) -> laravel::Result<()> {
    let (mut firm, admin, _) = setup_firm_and_admin().await?;
    enable_erp_ai(&mut firm, &admin).await?;

    let old_case = create!(LegalCase::factory() {
        firm_id: firm.id,
        title: "Caso Arquivado Retenção".to_string(),
        status: "archived".to_string(),
        closed_on: Some(civil::date(2019, 1, 10)),
    })
    .await?;

    // General session and run (`legal_case_id: None`) that proposed an action for `old_case`.
    let texts = ("Sessão geral", "Propor para o caso", None);
    let (session, run) = seed_general_run((firm.id, admin.id), texts, 0).await?;
    let subtask = seed_done_subtask(firm.id, run.id, "Propor", None).await?;
    let proposal = seed_pending_proposal(firm.id, (&session, &run, &subtask), old_case.id).await?;

    app::services::retention::purge_case(civil::date(2026, 12, 5), &old_case).await?;

    let scrubbed = AgentProposal::find(proposal.id).await?.unwrap();
    assert_eq!(text(&scrubbed.title_encrypted), "[eliminado]");
    assert_eq!(text(&scrubbed.payload_encrypted), "[eliminado]");

    Ok(())
}

/// An approved firm memory without a case, indexed for RAG.
async fn seed_indexed_memory(firm_id: i64, admin_id: i64) -> laravel::Result<FirmMemory> {
    let now = laravel::now().timestamp();
    let mem = create!(FirmMemory {
        firm_id: firm_id,
        user_id: Some(admin_id),
        legal_case_id: None::<i64>,
        scope: app::models::firm_memory::SCOPE_FIRM.to_string(),
        status: app::models::firm_memory::STATUS_APPROVED.to_string(),
        title_encrypted: "Nota sem caso".to_string(),
        content_encrypted: "Segredo comercial sem processo vinculado.".to_string(),
        proposed_by_agent: None::<String>,
        approved_by_id: Some(admin_id),
        approved_at: Some(now),
        created_at: now,
        updated_at: now,
    })
    .await?;
    let provider_embed = app::services::agents::FakeLlmProvider;
    assert_eq!(
        app::services::rag::index_firm_memory(firm_id, mem.id, &provider_embed, "gemini-embedding-001", 1536).await?,
        1
    );
    Ok(mem)
}

fn memory_search_provider(memory_id: i64) -> ScriptedProvider {
    ScriptedProvider::new(vec![
        // Orchestrator
        completion(
            r#"{"subtasks":[{"agent_type":"processo","objective":"Buscar nota"}]}"#,
            vec![],
            20,
            "req-1",
        ),
        // Subtask calls buscar_documentos
        completion(
            "",
            vec![ToolCall {
                id: "tc-1".to_string(),
                name: "buscar_documentos".to_string(),
                arguments: serde_json::json!({
                    "query": "Segredo comercial sem processo vinculado.",
                    "source_types": ["firm_memory"]
                }),
            }],
            20,
            "req-2",
        ),
        // Subtask finishes
        completion(&format!("Encontrado [memoria:{memory_id}]"), vec![], 20, "req-3"),
        // Synthesiser
        completion(
            &format!("Resumo com citação [memoria:{memory_id}]"),
            vec![],
            20,
            "req-4",
        ),
    ])
}

async fn run_memory_search(firm_id: i64, admin: &User, memory_id: i64) -> laravel::Result<AgentRun> {
    let session = create!(AgentSession {
        firm_id: firm_id,
        user_id: admin.id,
        legal_case_id: None::<i64>,
        title_encrypted: "Sessão RAG sem caso".to_string(),
    })
    .await?;
    let run = create!(AgentRun {
        firm_id: firm_id,
        session_id: session.id,
        user_id: admin.id,
        legal_case_id: None::<i64>,
        status: "queued".to_string(),
        prompt_encrypted: "Buscar segredo comercial".to_string(),
        token_budget: 10_000,
        tokens_used: 0,
    })
    .await?;
    let scripted = memory_search_provider(memory_id);
    Box::pin(execute_run_with_budgets(
        &scripted,
        admin,
        run,
        RuntimeBudgets::default(),
    ))
    .await
}

#[laravel::test(app = app_with_gemini)]
async fn unlinked_rag_hit_records_source_touch_and_scrubs_run_on_source_delete(
    app: Application,
) -> laravel::Result<()> {
    let (mut firm, admin, _) = setup_firm_and_admin().await?;
    enable_erp_ai(&mut firm, &admin).await?;
    let mem = seed_indexed_memory(firm.id, admin.id).await?;

    let finished = run_memory_search(firm.id, &admin, mem.id).await?;
    assert_eq!(finished.status, "completed");

    let source_touches: i64 = db::query!(
        "SELECT COUNT(*) FROM agent_tool_call_sources
         WHERE firm_id = {firm.id} AND run_id = {finished.id} AND source_type = 'firm_memory' AND source_id = {mem.id}"
    )
    .scalar()
    .await?
    .unwrap_or(0);
    assert_eq!(source_touches, 1);

    // Deleting the unlinked memory scrubs the run that touched it.
    app.delete(format!("/erp/juridico/memoria/{}", mem.id))
        .acting_as(&admin)
        .await
        .assert_redirect();

    let run_after = AgentRun::find_or_fail(finished.id).await?;
    assert!(run_after.answer_encrypted.is_none());
    let tc_after = AgentToolCall::query()
        .filter(AgentToolCall::firm_id.eq(firm.id) & AgentToolCall::run_id.eq(finished.id))
        .first_or_fail()
        .await?;
    assert!(tc_after.result_encrypted.is_none());

    Ok(())
}
