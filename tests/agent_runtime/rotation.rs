use super::setup_firm_and_admin;
use app::models::{AgentMessageRecord, AgentRun, AgentSession, AgentSubtask, AgentToolCall, FirmUser, LegalCase, User};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::civil;
use serde_json::json;

const ROTATION_PREVIOUS_KEY: &str = "test-only-old-key-for-agent-key!";

fn app_with_rotated_keys() -> Application {
    app::testing::configure()
        .with_env("APP_CIPHER", "AES-256-CBC")
        .with_env("APP_PREVIOUS_KEYS", ROTATION_PREVIOUS_KEY)
        .create()
}

#[laravel::test(app = app_with_rotated_keys)]
async fn append_only_trigger_blocks_plain_update_and_key_rotation_rewraps_all_five_tables(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin().await?;

    let old_encrypter = laravel::crypt::Encrypter::new(ROTATION_PREVIOUS_KEY, laravel::crypt::Cipher::Aes256Cbc)?;
    let enc = |s: &str| old_encrypter.encrypt_string(s).unwrap();

    let session = create!(AgentSession {
        firm_id: firm.id,
        user_id: admin.id,
        legal_case_id: None,
        title_encrypted: "temp".to_string(),
    })
    .await?;
    let run = create!(AgentRun {
        firm_id: firm.id,
        session_id: session.id,
        user_id: admin.id,
        legal_case_id: None,
        status: "completed".to_string(),
        prompt_encrypted: "temp".to_string(),
        plan_json_encrypted: Some("[]".to_string()),
        answer_encrypted: Some("temp".to_string()),
        citations_json_encrypted: Some("{}".to_string()),
        token_budget: 1000,
        tokens_used: 10,
    })
    .await?;
    let subtask = create!(AgentSubtask {
        firm_id: firm.id,
        run_id: run.id,
        agent_type: "processo".to_string(),
        status: "done".to_string(),
        objective_encrypted: "temp".to_string(),
        output_encrypted: Some("temp".to_string()),
        steps_used: 1,
        tokens_used: 10,
    })
    .await?;
    let msg = create!(AgentMessageRecord {
        firm_id: firm.id,
        session_id: session.id,
        run_id: run.id,
        subtask_id: Some(subtask.id),
        role: "subagent".to_string(),
        content_encrypted: "temp".to_string(),
        created_at: laravel::now().timestamp(),
    })
    .await?;
    let tc = create!(AgentToolCall {
        firm_id: firm.id,
        run_id: run.id,
        subtask_id: subtask.id,
        tool_name: "get_case_summary".to_string(),
        argument_ids_json: "{}".to_string(),
        outcome: "ok".to_string(),
        result_encrypted: Some("temp".to_string()),
        created_at: laravel::now().timestamp(),
    })
    .await?;

    let s_old = enc("Título antigo");
    let r_p_old = enc("Prompt antigo");
    let r_a_old = enc("Resposta antiga");
    let st_o_old = enc("Objetivo antigo");
    let st_out_old = enc("Saída antiga");
    let m_old = enc("Mensagem antiga");
    let tc_old = enc("{\"ok\":true}");
    let s_id = session.id;
    let r_id = run.id;
    let st_id = subtask.id;
    let m_id = msg.id;
    let tc_id = tc.id;

    db::query!("UPDATE agent_sessions SET title_encrypted = {s_old} WHERE id = {s_id}")
        .update()
        .await?;
    db::query!("UPDATE agent_runs SET prompt_encrypted = {r_p_old}, answer_encrypted = {r_a_old} WHERE id = {r_id}")
        .update()
        .await?;
    db::query!(
        "UPDATE agent_subtasks SET objective_encrypted = {st_o_old}, output_encrypted = {st_out_old} WHERE id = {st_id}"
    )
    .update()
    .await?;
    db::query!("UPDATE agent_messages SET content_encrypted = {m_old} WHERE id = {m_id}")
        .update()
        .await?;
    db::transaction(async |tx| {
        tx.query("SELECT set_config('actaz.agent_key_rotation', 'on', true)")
            .select_one()
            .await?;
        tx.query("UPDATE agent_tool_calls SET result_encrypted = $1 WHERE id = $2")
            .bind(&tc_old)
            .bind(tc_id)
            .update()
            .await?;
        tx.query("SELECT set_config('actaz.agent_key_rotation', 'off', true)")
            .select_one()
            .await?;
        Ok(())
    })
    .await?;

    // Plain UPDATE on agent_tool_calls (without GUC) MUST be rejected by the trigger.
    assert!(
        db::query!("UPDATE agent_tool_calls SET result_encrypted = 'tampered' WHERE id = {tc_id}")
            .update()
            .await
            .is_err()
    );

    Box::pin(app.command("sealed:rotate-keys").into_future())
        .await
        .assert_successful();

    let s_after = AgentSession::find_or_fail(s_id).await?;
    assert!(!s_after.title_encrypted.uses_previous_key());
    assert_eq!(s_after.title_encrypted.as_str(), "Título antigo");

    let r_after = AgentRun::find_or_fail(r_id).await?;
    assert!(!r_after.prompt_encrypted.uses_previous_key());
    assert_eq!(r_after.prompt_encrypted.as_str(), "Prompt antigo");
    assert!(!r_after.answer_encrypted.as_ref().unwrap().uses_previous_key());
    assert_eq!(r_after.answer_encrypted.as_ref().unwrap().as_str(), "Resposta antiga");

    let st_after = AgentSubtask::find_or_fail(st_id).await?;
    assert!(!st_after.objective_encrypted.uses_previous_key());
    assert_eq!(st_after.objective_encrypted.as_str(), "Objetivo antigo");
    assert!(!st_after.output_encrypted.as_ref().unwrap().uses_previous_key());
    assert_eq!(st_after.output_encrypted.as_ref().unwrap().as_str(), "Saída antiga");

    let m_after = AgentMessageRecord::find_or_fail(m_id).await?;
    assert!(!m_after.content_encrypted.uses_previous_key());
    assert_eq!(m_after.content_encrypted.as_str(), "Mensagem antiga");

    let tc_after = AgentToolCall::find_or_fail(tc_id).await?;
    assert!(!tc_after.result_encrypted.as_ref().unwrap().uses_previous_key());
    assert_eq!(tc_after.result_encrypted.as_ref().unwrap().as_str(), "{\"ok\":true}");

    Ok(())
}

#[laravel::test]
async fn retention_and_member_removal_scrub_agent_payloads_while_keeping_tool_audit(
    _: Application,
) -> laravel::Result<()> {
    let (firm, admin, admin_profile) = setup_firm_and_admin().await?;
    let archived_case = create!(LegalCase::factory() {
        firm_id: firm.id,
        title: "Caso Arquivado".to_string(),
        status: "archived".to_string(),
        closed_on: Some(civil::date(2020, 1, 1)),
    })
    .await?;

    let member_user = create!(User::factory() {}).await?;
    let membership = create!(FirmUser {
        firm_id: firm.id,
        user_id: member_user.id,
        profile_id: admin_profile.id,
        active: true,
    })
    .await?;

    let case_session = create!(AgentSession {
        firm_id: firm.id,
        user_id: admin.id,
        legal_case_id: Some(archived_case.id),
        title_encrypted: "Sessão Arquivada".to_string(),
    })
    .await?;
    let case_run = create!(AgentRun {
        firm_id: firm.id,
        session_id: case_session.id,
        user_id: admin.id,
        legal_case_id: Some(archived_case.id),
        status: "completed".to_string(),
        prompt_encrypted: "Prompt Arquivado".to_string(),
        plan_json_encrypted: Some("[]".to_string()),
        answer_encrypted: Some("Resposta Arquivada".to_string()),
        citations_json_encrypted: Some("{}".to_string()),
        token_budget: 1000,
        tokens_used: 10,
    })
    .await?;
    let case_subtask = create!(AgentSubtask {
        firm_id: firm.id,
        run_id: case_run.id,
        agent_type: "processo".to_string(),
        status: "done".to_string(),
        objective_encrypted: "Objetivo Arquivado".to_string(),
        output_encrypted: Some("Saída Arquivada".to_string()),
        steps_used: 1,
        tokens_used: 10,
    })
    .await?;
    let case_msg = create!(AgentMessageRecord {
        firm_id: firm.id,
        session_id: case_session.id,
        run_id: case_run.id,
        subtask_id: Some(case_subtask.id),
        role: "synthesiser".to_string(),
        content_encrypted: "Mensagem Arquivada".to_string(),
        created_at: laravel::now().timestamp(),
    })
    .await?;
    let case_tc = create!(AgentToolCall {
        firm_id: firm.id,
        run_id: case_run.id,
        subtask_id: case_subtask.id,
        tool_name: "get_case_summary".to_string(),
        argument_ids_json: json!({ "legal_case_id": archived_case.id }).to_string(),
        outcome: "ok".to_string(),
        result_encrypted: Some("{\"excerpt\":\"caso\"}".to_string()),
        created_at: laravel::now().timestamp(),
    })
    .await?;

    let member_session = create!(AgentSession {
        firm_id: firm.id,
        user_id: member_user.id,
        legal_case_id: None,
        title_encrypted: "Sessão Membro".to_string(),
    })
    .await?;
    let member_run = create!(AgentRun {
        firm_id: firm.id,
        session_id: member_session.id,
        user_id: member_user.id,
        legal_case_id: None,
        status: "completed".to_string(),
        prompt_encrypted: "Prompt Membro".to_string(),
        answer_encrypted: Some("Resposta Membro".to_string()),
        token_budget: 1000,
        tokens_used: 10,
    })
    .await?;
    let member_subtask = create!(AgentSubtask {
        firm_id: firm.id,
        run_id: member_run.id,
        agent_type: "processo".to_string(),
        status: "done".to_string(),
        objective_encrypted: "Objetivo Membro".to_string(),
        output_encrypted: Some("Saída Membro".to_string()),
        steps_used: 1,
        tokens_used: 10,
    })
    .await?;
    let member_tc = create!(AgentToolCall {
        firm_id: firm.id,
        run_id: member_run.id,
        subtask_id: member_subtask.id,
        tool_name: "get_case_summary".to_string(),
        argument_ids_json: "{}".to_string(),
        outcome: "ok".to_string(),
        result_encrypted: Some("{\"excerpt\":\"membro\"}".to_string()),
        created_at: laravel::now().timestamp(),
    })
    .await?;

    Box::pin(app::services::retention::purge_case(
        civil::date(2026, 12, 5),
        &archived_case,
    ))
    .await?;

    assert_eq!(
        AgentSession::find_or_fail(case_session.id)
            .await?
            .title_encrypted
            .as_str(),
        "[eliminado]"
    );
    let purged_run = AgentRun::find_or_fail(case_run.id).await?;
    assert_eq!(purged_run.prompt_encrypted.as_str(), "[eliminado]");
    assert!(purged_run.answer_encrypted.is_none());
    assert!(purged_run.plan_json_encrypted.is_none());
    assert!(purged_run.citations_json_encrypted.is_none());
    let purged_subtask = AgentSubtask::find_or_fail(case_subtask.id).await?;
    assert_eq!(purged_subtask.objective_encrypted.as_str(), "[eliminado]");
    assert!(purged_subtask.output_encrypted.is_none());
    assert_eq!(
        AgentMessageRecord::find_or_fail(case_msg.id)
            .await?
            .content_encrypted
            .as_str(),
        "[eliminado]"
    );
    let purged_tc = AgentToolCall::find_or_fail(case_tc.id).await?;
    assert_eq!(purged_tc.tool_name, "get_case_summary");
    assert!(purged_tc.result_encrypted.is_none());

    Box::pin(app::services::member_removal::remove(&membership)).await?;
    assert_eq!(
        AgentSession::find_or_fail(member_session.id)
            .await?
            .title_encrypted
            .as_str(),
        "[removido]"
    );
    let removed_run = AgentRun::find_or_fail(member_run.id).await?;
    assert_eq!(removed_run.prompt_encrypted.as_str(), "[removido]");
    assert!(removed_run.answer_encrypted.is_none());
    let removed_tc = AgentToolCall::find_or_fail(member_tc.id).await?;
    assert_eq!(removed_tc.tool_name, "get_case_summary");
    assert!(removed_tc.result_encrypted.is_none());

    Ok(())
}
