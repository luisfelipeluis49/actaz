use super::{ScriptedProvider, app_with_gemini, completion, enable_erp_ai_for_firm, setup_firm_and_admin};
use app::models::{
    AgentMessageRecord, AgentProposal, AgentRun, AgentSession, AgentSubtask, AgentToolCall, AgentToolCallCase,
    FirmMemory, LegalCase,
};
use app::services::agent_runtime::tools::execute_tool;
use app::services::agent_runtime::{RuntimeBudgets, SubagentType, execute_run_with_budgets};
use app::services::agents::{FakeLlmProvider, ToolCall};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::civil;
use serde_json::json;

#[laravel::test]
async fn erasure_and_sealing_scrub_runs_that_touched_case_via_tool_calls(_: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin().await?;

    // 1. Sealing a case scrubs an unlinked run (`legal_case_id = None`) that touched it via tool call.
    let mut case_to_seal = create!(LegalCase::factory() {
        firm_id: firm.id,
        title: "Processo Para Sigilo Posterior",
        responsible_user_id: Some(admin.id),
    })
    .await?;

    let unlinked_session = create!(AgentSession {
        firm_id: firm.id,
        user_id: admin.id,
        legal_case_id: None,
        title_encrypted: "Sessão geral sem processo vinculado".to_string(),
    })
    .await?;
    let unlinked_run = create!(AgentRun {
        firm_id: firm.id,
        session_id: unlinked_session.id,
        user_id: admin.id,
        legal_case_id: None,
        status: "completed".to_string(),
        prompt_encrypted: "Resuma o processo citado".to_string(),
        answer_encrypted: Some(format!("Resumo [processo:{}]", case_to_seal.id)),
        token_budget: 10_000,
        tokens_used: 30,
    })
    .await?;
    let unlinked_subtask = create!(AgentSubtask {
        firm_id: firm.id,
        run_id: unlinked_run.id,
        agent_type: "processo".to_string(),
        status: "done".to_string(),
        objective_encrypted: "Consultar processo".to_string(),
        output_encrypted: Some("Dados do processo".to_string()),
        steps_used: 1,
        tokens_used: 10,
    })
    .await?;
    let unlinked_msg = create!(AgentMessageRecord {
        firm_id: firm.id,
        session_id: unlinked_session.id,
        run_id: unlinked_run.id,
        subtask_id: Some(unlinked_subtask.id),
        role: "subagent".to_string(),
        content_encrypted: "Conteúdo antes do sigilo".to_string(),
        created_at: laravel::now().timestamp(),
    })
    .await?;

    let provider = FakeLlmProvider;
    execute_tool(
        &admin,
        firm.id,
        unlinked_run.id,
        unlinked_subtask.id,
        SubagentType::Processo,
        None,
        &provider,
        "gemini-embedding-001",
        &ToolCall {
            id: "seal-tc-1".to_string(),
            name: "get_case_summary".to_string(),
            arguments: json!({ "legal_case_id": case_to_seal.id }),
        },
    )
    .await?;

    let linked_rows = AgentToolCallCase::query()
        .filter(AgentToolCallCase::run_id.eq(unlinked_run.id) & AgentToolCallCase::legal_case_id.eq(case_to_seal.id))
        .get()
        .await?;
    assert_eq!(linked_rows.len(), 1);

    let cid = case_to_seal.id;
    let rid = unlinked_run.id;
    let plain_update_case_link =
        db::query!("UPDATE agent_tool_call_cases SET legal_case_id = {cid} WHERE run_id = {rid}")
            .update()
            .await;
    assert!(
        plain_update_case_link.is_err(),
        "agent_tool_call_cases must reject plain UPDATE via append-only trigger"
    );

    let text_before_seal = case_to_seal.text();
    case_to_seal.write_text(text_before_seal, true).await?;

    let sealed_run = AgentRun::find_or_fail(unlinked_run.id).await?;
    assert_eq!(sealed_run.prompt_encrypted.as_str(), "[sigiloso]");
    assert!(sealed_run.answer_encrypted.is_none());
    let sealed_msg = AgentMessageRecord::find_or_fail(unlinked_msg.id).await?;
    assert_eq!(sealed_msg.content_encrypted.as_str(), "[sigiloso]");
    let sealed_session = AgentSession::find_or_fail(unlinked_session.id).await?;
    assert_eq!(sealed_session.title_encrypted.as_str(), "[sigiloso]");
    let sealed_tcs = AgentToolCall::query()
        .filter(AgentToolCall::run_id.eq(unlinked_run.id))
        .get()
        .await?;
    assert_eq!(sealed_tcs.len(), 1);
    assert!(sealed_tcs[0].result_encrypted.is_none());

    // 2. Case erasure (`retention::purge_case`) also scrubs unlinked runs that touched the case via tool calls.
    let archived_case = create!(LegalCase::factory() {
        firm_id: firm.id,
        title: "Processo Arquivado Para Eliminação",
        status: "archived",
        closed_on: Some(civil::date(2019, 1, 10)),
        responsible_user_id: Some(admin.id),
    })
    .await?;
    let erase_session = create!(AgentSession {
        firm_id: firm.id,
        user_id: admin.id,
        legal_case_id: None,
        title_encrypted: "Sessão geral que tocou processo arquivado".to_string(),
    })
    .await?;
    let erase_run = create!(AgentRun {
        firm_id: firm.id,
        session_id: erase_session.id,
        user_id: admin.id,
        legal_case_id: None,
        status: "completed".to_string(),
        prompt_encrypted: "Prompt do processo arquivado".to_string(),
        answer_encrypted: Some("Resposta do processo arquivado".to_string()),
        token_budget: 10_000,
        tokens_used: 25,
    })
    .await?;
    let erase_subtask = create!(AgentSubtask {
        firm_id: firm.id,
        run_id: erase_run.id,
        agent_type: "processo".to_string(),
        status: "done".to_string(),
        objective_encrypted: "Ler arquivado".to_string(),
        steps_used: 1,
        tokens_used: 10,
    })
    .await?;
    execute_tool(
        &admin,
        firm.id,
        erase_run.id,
        erase_subtask.id,
        SubagentType::Processo,
        None,
        &provider,
        "gemini-embedding-001",
        &ToolCall {
            id: "erase-tc-1".to_string(),
            name: "get_case_summary".to_string(),
            arguments: json!({ "legal_case_id": archived_case.id }),
        },
    )
    .await?;

    app::services::retention::purge_case(civil::date(2026, 12, 5), &archived_case).await?;

    let purged_run = AgentRun::find_or_fail(erase_run.id).await?;
    assert_eq!(purged_run.prompt_encrypted.as_str(), "[eliminado]");
    assert!(purged_run.answer_encrypted.is_none());
    let purged_tcs = AgentToolCall::query()
        .filter(AgentToolCall::run_id.eq(erase_run.id))
        .get()
        .await?;
    assert_eq!(purged_tcs.len(), 1);
    assert!(purged_tcs[0].result_encrypted.is_none());

    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn case_erasure_scrubs_proposals_linked_directly_to_case_in_general_session(
    _: Application,
) -> laravel::Result<()> {
    let (mut firm, admin, _) = setup_firm_and_admin().await?;
    enable_erp_ai_for_firm(&mut firm, &admin).await?;

    let old_case = create!(LegalCase::factory() {
        firm_id: firm.id,
        title: "Caso Arquivado Retenção".to_string(),
        status: "archived".to_string(),
        closed_on: Some(civil::date(2019, 1, 10)),
    })
    .await?;

    // General session and run (`legal_case_id: None`) that proposed an action for `old_case`.
    let session = create!(AgentSession {
        firm_id: firm.id,
        user_id: admin.id,
        legal_case_id: None,
        title_encrypted: "Sessão geral".to_string(),
    })
    .await?;
    let run = create!(AgentRun {
        firm_id: firm.id,
        session_id: session.id,
        user_id: admin.id,
        legal_case_id: None,
        status: "completed".to_string(),
        prompt_encrypted: "Propor para o caso".to_string(),
        token_budget: 10_000,
        tokens_used: 0,
    })
    .await?;
    let subtask = create!(AgentSubtask {
        firm_id: firm.id,
        run_id: run.id,
        agent_type: "processo".to_string(),
        status: "done".to_string(),
        objective_encrypted: "Propor".to_string(),
        steps_used: 1,
        tokens_used: 10,
    })
    .await?;
    let proposal = create!(AgentProposal {
        firm_id: firm.id,
        session_id: session.id,
        run_id: run.id,
        subtask_id: subtask.id,
        legal_case_id: Some(old_case.id),
        agent_type: "processo".to_string(),
        kind: "create_task".to_string(),
        status: "pending".to_string(),
        title_encrypted: "Título sensível do caso".to_string(),
        payload_encrypted: "{\"title\":\"Dados pessoais\"}".to_string(),
        created_at: laravel::now().timestamp(),
        updated_at: laravel::now().timestamp(),
    })
    .await?;

    app::services::retention::purge_case(civil::date(2026, 12, 5), &old_case).await?;

    let scrubbed = AgentProposal::find(proposal.id).await?.unwrap();
    assert_eq!(scrubbed.title_encrypted.as_str(), "[eliminado]");
    assert_eq!(scrubbed.payload_encrypted.as_str(), "[eliminado]");

    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn unlinked_rag_hit_records_source_touch_and_scrubs_run_on_source_delete(
    app: Application,
) -> laravel::Result<()> {
    let (mut firm, admin, _) = setup_firm_and_admin().await?;
    enable_erp_ai_for_firm(&mut firm, &admin).await?;

    let now = laravel::now().timestamp();
    let mem = create!(FirmMemory {
        firm_id: firm.id,
        user_id: Some(admin.id),
        legal_case_id: None::<i64>,
        scope: app::models::firm_memory::SCOPE_FIRM.to_string(),
        status: app::models::firm_memory::STATUS_APPROVED.to_string(),
        title_encrypted: "Nota sem caso".to_string(),
        content_encrypted: "Segredo comercial sem processo vinculado.".to_string(),
        proposed_by_agent: None::<String>,
        approved_by_id: Some(admin.id),
        approved_at: Some(now),
        created_at: now,
        updated_at: now,
    })
    .await?;
    let provider_embed = app::services::agents::FakeLlmProvider;
    assert_eq!(
        app::services::rag::index_firm_memory(firm.id, mem.id, &provider_embed, "gemini-embedding-001", 1536).await?,
        1
    );

    let scripted = ScriptedProvider::new(vec![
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
        completion(&format!("Encontrado [memoria:{}]", mem.id), vec![], 20, "req-3"),
        // Synthesiser
        completion(&format!("Resumo com citação [memoria:{}]", mem.id), vec![], 20, "req-4"),
    ]);

    let session = create!(AgentSession {
        firm_id: firm.id,
        user_id: admin.id,
        legal_case_id: None::<i64>,
        title_encrypted: "Sessão RAG sem caso".to_string(),
    })
    .await?;
    let run = create!(AgentRun {
        firm_id: firm.id,
        session_id: session.id,
        user_id: admin.id,
        legal_case_id: None::<i64>,
        status: "queued".to_string(),
        prompt_encrypted: "Buscar segredo comercial".to_string(),
        token_budget: 10_000,
        tokens_used: 0,
    })
    .await?;

    let finished = Box::pin(execute_run_with_budgets(
        &scripted,
        &admin,
        run,
        RuntimeBudgets::default(),
    ))
    .await?;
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
