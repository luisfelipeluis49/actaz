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

/// A session and a completed run for `user_id`; `with_plan` also stores a plan and citations.
async fn seed_session_and_run(
    (firm_id, user_id): (i64, i64),
    case_id: Option<i64>,
    (title, prompt, answer): (&str, &str, &str),
    with_plan: bool,
) -> laravel::Result<(AgentSession, AgentRun)> {
    let session = create!(AgentSession {
        firm_id: firm_id,
        user_id: user_id,
        legal_case_id: case_id,
        title_encrypted: title.to_string(),
    })
    .await?;
    let run = create!(AgentRun {
        firm_id: firm_id,
        session_id: session.id,
        user_id: user_id,
        legal_case_id: case_id,
        status: "completed".to_string(),
        prompt_encrypted: prompt.to_string(),
        plan_json_encrypted: with_plan.then(|| "[]".to_string()),
        answer_encrypted: Some(answer.to_string()),
        citations_json_encrypted: with_plan.then(|| "{}".to_string()),
        token_budget: 1000,
        tokens_used: 10,
    })
    .await?;
    Ok((session, run))
}

async fn seed_done_subtask(
    firm_id: i64,
    run_id: i64,
    (objective, output): (&str, &str),
) -> laravel::Result<AgentSubtask> {
    create!(AgentSubtask {
        firm_id: firm_id,
        run_id: run_id,
        agent_type: "processo".to_string(),
        status: "done".to_string(),
        objective_encrypted: objective.to_string(),
        output_encrypted: Some(output.to_string()),
        steps_used: 1,
        tokens_used: 10,
    })
    .await
}

async fn seed_tool_call(
    firm_id: i64,
    (run_id, subtask_id): (i64, i64),
    (argument_ids_json, result): (String, &str),
) -> laravel::Result<AgentToolCall> {
    create!(AgentToolCall {
        firm_id: firm_id,
        run_id: run_id,
        subtask_id: subtask_id,
        tool_name: "get_case_summary".to_string(),
        argument_ids_json: argument_ids_json,
        outcome: "ok".to_string(),
        result_encrypted: Some(result.to_string()),
        created_at: laravel::now().timestamp(),
    })
    .await
}

async fn seed_message(
    firm_id: i64,
    session: &AgentSession,
    run: &AgentRun,
    subtask_id: i64,
    role: &str,
    text: &str,
) -> laravel::Result<AgentMessageRecord> {
    create!(AgentMessageRecord {
        firm_id: firm_id,
        session_id: session.id,
        run_id: run.id,
        subtask_id: Some(subtask_id),
        role: role.to_string(),
        content_encrypted: text.to_string(),
        created_at: laravel::now().timestamp(),
    })
    .await
}

/// Ids of one session with its run, subtask, message and tool call.
struct RotationIds {
    session: i64,
    run: i64,
    subtask: i64,
    message: i64,
    tool_call: i64,
}

async fn seed_rotation_rows(firm_id: i64, admin_id: i64) -> laravel::Result<RotationIds> {
    let (session, run) = seed_session_and_run((firm_id, admin_id), None, ("temp", "temp", "temp"), true).await?;
    let subtask = seed_done_subtask(firm_id, run.id, ("temp", "temp")).await?;
    let msg = seed_message(firm_id, &session, &run, subtask.id, "subagent", "temp").await?;
    let tc = seed_tool_call(firm_id, (run.id, subtask.id), ("{}".to_string(), "temp")).await?;
    Ok(RotationIds {
        session: session.id,
        run: run.id,
        subtask: subtask.id,
        message: msg.id,
        tool_call: tc.id,
    })
}

/// Rewrites every row with ciphertext produced by the previous key.
async fn encrypt_rows_with_previous_key(ids: &RotationIds) -> laravel::Result<()> {
    let old_encrypter = laravel::crypt::Encrypter::new(ROTATION_PREVIOUS_KEY, laravel::crypt::Cipher::Aes256Cbc)?;
    let enc = |s: &str| old_encrypter.encrypt_string(s).unwrap();
    let s_old = enc("Título antigo");
    let r_p_old = enc("Prompt antigo");
    let r_a_old = enc("Resposta antiga");
    let st_o_old = enc("Objetivo antigo");
    let st_out_old = enc("Saída antiga");
    let m_old = enc("Mensagem antiga");
    let tc_old = enc("{\"ok\":true}");
    let (s_id, r_id, st_id, m_id) = (ids.session, ids.run, ids.subtask, ids.message);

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
    rewrite_tool_call_result(ids.tool_call, &tc_old).await
}

/// The append-only trigger only allows the rewrite while the key-rotation GUC is on.
async fn rewrite_tool_call_result(tc_id: i64, tc_old: &str) -> laravel::Result<()> {
    db::transaction(async |tx| {
        tx.query("SELECT set_config('actaz.agent_key_rotation', 'on', true)")
            .select_one()
            .await?;
        tx.query("UPDATE agent_tool_calls SET result_encrypted = $1 WHERE id = $2")
            .bind(tc_old)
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
    Ok(())
}

async fn assert_rows_rewrapped(ids: &RotationIds) -> laravel::Result<()> {
    let s_after = AgentSession::find_or_fail(ids.session).await?;
    assert!(!s_after.title_encrypted.uses_previous_key());
    assert_eq!(s_after.title_encrypted.as_str(), "Título antigo");

    let r_after = AgentRun::find_or_fail(ids.run).await?;
    assert!(!r_after.prompt_encrypted.uses_previous_key());
    assert_eq!(r_after.prompt_encrypted.as_str(), "Prompt antigo");
    assert!(!r_after.answer_encrypted.as_ref().unwrap().uses_previous_key());
    assert_eq!(r_after.answer_encrypted.as_ref().unwrap().as_str(), "Resposta antiga");

    let st_after = AgentSubtask::find_or_fail(ids.subtask).await?;
    assert!(!st_after.objective_encrypted.uses_previous_key());
    assert_eq!(st_after.objective_encrypted.as_str(), "Objetivo antigo");
    assert!(!st_after.output_encrypted.as_ref().unwrap().uses_previous_key());
    assert_eq!(st_after.output_encrypted.as_ref().unwrap().as_str(), "Saída antiga");

    let m_after = AgentMessageRecord::find_or_fail(ids.message).await?;
    assert!(!m_after.content_encrypted.uses_previous_key());
    assert_eq!(m_after.content_encrypted.as_str(), "Mensagem antiga");

    let tc_after = AgentToolCall::find_or_fail(ids.tool_call).await?;
    assert!(!tc_after.result_encrypted.as_ref().unwrap().uses_previous_key());
    assert_eq!(tc_after.result_encrypted.as_ref().unwrap().as_str(), "{\"ok\":true}");
    Ok(())
}

#[laravel::test(app = app_with_rotated_keys)]
async fn append_only_trigger_blocks_plain_update_and_key_rotation_rewraps_all_five_tables(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let ids = seed_rotation_rows(firm.id, admin.id).await?;
    encrypt_rows_with_previous_key(&ids).await?;

    Box::pin(app.command("sealed:rotate-keys").into_future())
        .await
        .assert_successful();

    assert_rows_rewrapped(&ids).await
}

/// The case's session tree no longer holds payloads, but the tool call row stays for audit.
async fn assert_case_tree_scrubbed(ids: (i64, i64, i64, i64, i64)) -> laravel::Result<()> {
    let (session_id, run_id, subtask_id, msg_id, tc_id) = ids;
    assert_eq!(
        AgentSession::find_or_fail(session_id).await?.title_encrypted.as_str(),
        "[eliminado]"
    );
    let purged_run = AgentRun::find_or_fail(run_id).await?;
    assert_eq!(purged_run.prompt_encrypted.as_str(), "[eliminado]");
    assert!(purged_run.answer_encrypted.is_none());
    assert!(purged_run.plan_json_encrypted.is_none());
    assert!(purged_run.citations_json_encrypted.is_none());
    let purged_subtask = AgentSubtask::find_or_fail(subtask_id).await?;
    assert_eq!(purged_subtask.objective_encrypted.as_str(), "[eliminado]");
    assert!(purged_subtask.output_encrypted.is_none());
    assert_eq!(
        AgentMessageRecord::find_or_fail(msg_id)
            .await?
            .content_encrypted
            .as_str(),
        "[eliminado]"
    );
    let purged_tc = AgentToolCall::find_or_fail(tc_id).await?;
    assert_eq!(purged_tc.tool_name, "get_case_summary");
    assert!(purged_tc.result_encrypted.is_none());
    Ok(())
}

/// An archived case's session tree, scrubbed by `retention::purge_case`.
async fn assert_case_purge_scrubs_tree(firm_id: i64, admin: &User) -> laravel::Result<()> {
    let archived_case = create!(LegalCase::factory() {
        firm_id: firm_id,
        title: "Caso Arquivado".to_string(),
        status: "archived".to_string(),
        closed_on: Some(civil::date(2020, 1, 1)),
    })
    .await?;
    let texts = ("Sessão Arquivada", "Prompt Arquivado", "Resposta Arquivada");
    let (case_session, case_run) =
        seed_session_and_run((firm_id, admin.id), Some(archived_case.id), texts, true).await?;
    let case_subtask = seed_done_subtask(firm_id, case_run.id, ("Objetivo Arquivado", "Saída Arquivada")).await?;
    let case_msg = seed_message(
        firm_id,
        &case_session,
        &case_run,
        case_subtask.id,
        "synthesiser",
        "Mensagem Arquivada",
    )
    .await?;
    let args = json!({ "legal_case_id": archived_case.id }).to_string();
    let case_tc = seed_tool_call(
        firm_id,
        (case_run.id, case_subtask.id),
        (args, "{\"excerpt\":\"caso\"}"),
    )
    .await?;

    Box::pin(app::services::retention::purge_case(
        civil::date(2026, 12, 5),
        &archived_case,
    ))
    .await?;

    assert_case_tree_scrubbed((case_session.id, case_run.id, case_subtask.id, case_msg.id, case_tc.id)).await
}

/// A removed member's session tree is scrubbed by `member_removal::remove`.
async fn assert_member_removal_scrubs_tree(firm_id: i64, admin_profile_id: i64) -> laravel::Result<()> {
    let member_user = create!(User::factory() {}).await?;
    let membership = create!(FirmUser {
        firm_id: firm_id,
        user_id: member_user.id,
        profile_id: admin_profile_id,
        active: true,
    })
    .await?;
    let texts = ("Sessão Membro", "Prompt Membro", "Resposta Membro");
    let (member_session, member_run) = seed_session_and_run((firm_id, member_user.id), None, texts, false).await?;
    let member_subtask = seed_done_subtask(firm_id, member_run.id, ("Objetivo Membro", "Saída Membro")).await?;
    let member_tc = seed_tool_call(
        firm_id,
        (member_run.id, member_subtask.id),
        ("{}".to_string(), "{\"excerpt\":\"membro\"}"),
    )
    .await?;

    Box::pin(app::services::member_removal::remove(
        membership.user_id,
        &membership,
        &Default::default(),
    ))
    .await?;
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

#[laravel::test]
async fn retention_and_member_removal_scrub_agent_payloads_while_keeping_tool_audit(
    _: Application,
) -> laravel::Result<()> {
    let (firm, admin, admin_profile) = setup_firm_and_admin().await?;
    assert_case_purge_scrubs_tree(firm.id, &admin).await?;
    assert_member_removal_scrubs_tree(firm.id, admin_profile.id).await
}
