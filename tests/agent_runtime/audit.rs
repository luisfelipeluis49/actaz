use super::{grant_agent_use, seeded_user, setup_firm_and_admin};
use app::models::{
    ActivityLog, AgentMessageRecord, AgentRun, AgentSession, AgentSubtask, AgentToolCall, AgentToolCallCase, Firm,
    FirmUser, LegalCase, Profile, User,
};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

/// The owner's completed run holds a confidential prompt, plan, answer and citation.
async fn seed_confidential_run(firm_id: i64, owner: &User) -> laravel::Result<(AgentSession, AgentRun)> {
    let session = create!(AgentSession {
        firm_id: firm_id,
        user_id: owner.id,
        legal_case_id: None,
        title_encrypted: "Pergunta sigilosa do proprietário".to_string(),
    })
    .await?;
    let run = create!(AgentRun {
        firm_id: firm_id,
        session_id: session.id,
        user_id: owner.id,
        legal_case_id: None,
        status: "completed".to_string(),
        prompt_encrypted: "Prompt confidencial do dono".to_string(),
        plan_json_encrypted: Some(
            serde_json::json!([{"agent_type":"processo","objective":"Objetivo confidencial do dono"}]).to_string(),
        ),
        answer_encrypted: Some("Resposta confidencial [sem fonte vinculada]".to_string()),
        citations_json_encrypted: Some(confidential_citations().to_string()),
        token_budget: 10_000,
        tokens_used: 42,
    })
    .await?;
    seed_confidential_trail(firm_id, run.id).await?;
    Ok((session, run))
}

async fn seed_confidential_trail(firm_id: i64, run_id: i64) -> laravel::Result<()> {
    let audit_subtask = create!(AgentSubtask {
        firm_id: firm_id,
        run_id: run_id,
        agent_type: "processo".to_string(),
        status: "done".to_string(),
        objective_encrypted: "Objetivo confidencial do dono".to_string(),
        steps_used: 1,
        tokens_used: 10,
    })
    .await?;
    create!(AgentToolCall {
        firm_id: firm_id,
        run_id: run_id,
        subtask_id: audit_subtask.id,
        tool_name: "buscar_documentos".to_string(),
        argument_ids_json: "{}".to_string(),
        cited_refs_json: Some(r#"["documento:99"]"#.to_string()),
        outcome: "ok".to_string(),
        result_encrypted: None::<String>,
        created_at: laravel::now().timestamp(),
    })
    .await?;
    Ok(())
}

fn confidential_citations() -> serde_json::Value {
    serde_json::json!({
        "citations": [{
            "ref_key": "documento:99",
            "kind": "documento",
            "id": 99,
            "label": "Título confidencial do documento",
            "href": "/erp/juridico/documentos"
        }],
        "has_uncited_claims": false,
        "fabricated_citations": []
    })
}

async fn assert_all_not_found(app: &Application, urls: [&str; 3], user: &User) {
    for url in urls {
        app.get(url).acting_as(user).await.assert_status(404);
    }
}

/// A cross-firm user (even with the Administrator role in another firm) gets 404.
async fn create_foreign_administrator() -> laravel::Result<User> {
    let other_firm = create!(Firm::factory() {
        name: "Outro Escritório",
        slug: "outro-escritorio-audit",
    })
    .await?;
    let admin_profile = Profile::query()
        .filter(Profile::name.eq("Administrator"))
        .first()
        .await?
        .expect("admin profile");
    let outsider = create!(User::factory() {
        name: "Auditor Externo",
        email: "externo@outro.test",
    })
    .await?;
    create!(FirmUser {
        firm_id: other_firm.id,
        user_id: outsider.id,
        profile_id: admin_profile.id,
    })
    .await?;
    Ok(outsider)
}

/// Admin (has `agentes.auditar`) sees other user's session audit view and access is logged (IDs only).
/// Non-owner HTML/Inertia payload must NOT leak prompt, answer, or plan objectives (A2).
async fn assert_admin_audit_view_logged(
    app: &Application,
    (firm_id, admin, owner): (i64, &User, &User),
    session: &AgentSession,
) -> laravel::Result<()> {
    let audit_html = app
        .get(&format!("/erp/juridico/agentes/{}/auditoria", session.id))
        .acting_as(admin)
        .await
        .assert_status(200)
        .assert_header("cache-control", "private, no-store")
        .text();
    assert!(!audit_html.contains("Prompt confidencial"));
    assert!(!audit_html.contains("Resposta confidencial"));
    assert!(!audit_html.contains("Objetivo confidencial"));
    assert!(!audit_html.contains("Título confidencial do documento"));
    assert!(audit_html.contains("documento:99"));

    let logs = ActivityLog::query()
        .filter(
            ActivityLog::firm_id.eq(firm_id)
                & ActivityLog::user_id.eq(admin.id)
                & ActivityLog::action.eq("agent_session.audit_viewed")
                & ActivityLog::subject_id.eq(session.id),
        )
        .get()
        .await?;
    assert_eq!(logs.len(), 1);
    let meta_str = logs[0].metadata.to_string();
    assert!(!meta_str.contains("Prompt confidencial"));
    assert!(!meta_str.contains("Resposta confidencial"));
    assert_eq!(logs[0].metadata["session_id"], session.id);
    assert_eq!(logs[0].metadata["session_user_id"], owner.id);
    Ok(())
}

#[laravel::test]
async fn audit_view_permissions_access_logging_and_cross_firm_isolation(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let owner = seeded_user("autonomo@gammarogoncalves.com.br").await?;
    let other_user = seeded_user("colaborador@gammarogoncalves.com.br").await?;
    grant_agent_use(firm.id, &owner).await?;
    let (session, run) = seed_confidential_run(firm.id, &owner).await?;

    let audit_url = format!("/erp/juridico/agentes/{}/auditoria", session.id);
    let json_url = format!("/erp/juridico/agentes/{}/runs/{}/auditoria.json", session.id, run.id);
    let csv_url = format!("/erp/juridico/agentes/{}/runs/{}/auditoria.csv", session.id, run.id);
    let urls = [audit_url.as_str(), json_url.as_str(), csv_url.as_str()];

    // Owner sees own audit view with private, no-store cache-control.
    app.get(&audit_url)
        .acting_as(&owner)
        .await
        .assert_status(200)
        .assert_header("cache-control", "private, no-store");

    // Other user in same firm without `agentes.auditar` gets 404 on audit view and exports.
    assert_all_not_found(&app, urls, &other_user).await;
    assert_admin_audit_view_logged(&app, (firm.id, &admin, &owner), &session).await?;

    let outsider = create_foreign_administrator().await?;
    assert_all_not_found(&app, urls, &outsider).await;
    Ok(())
}

async fn seed_export_run(firm_id: i64, owner: &User, case_id: i64) -> laravel::Result<(AgentSession, AgentRun)> {
    let session = create!(AgentSession {
        firm_id: firm_id,
        user_id: owner.id,
        legal_case_id: Some(case_id),
        title_encrypted: "Sessão Export".to_string(),
    })
    .await?;
    let run = create!(AgentRun {
        firm_id: firm_id,
        session_id: session.id,
        user_id: owner.id,
        legal_case_id: Some(case_id),
        status: "completed".to_string(),
        prompt_encrypted: "SEGREDO_PROMPT_DONO".to_string(),
        answer_encrypted: Some(format!("SEGREDO_RESPOSTA_DONO [processo:{case_id}]")),
        citations_json_encrypted: Some(
            json!({
                "citations": [{
                    "ref_key": format!("processo:{case_id}"),
                    "kind": "processo",
                    "id": case_id,
                    "label": "Processo",
                    "href": format!("/erp/juridico/cases/{case_id}"),
                }],
                "has_uncited_claims": false,
                "fabricated_citations": []
            })
            .to_string(),
        ),
        token_budget: 10_000,
        tokens_used: 150,
    })
    .await?;
    Ok((session, run))
}

async fn seed_formula_model_message(
    firm_id: i64,
    session_id: i64,
    run_id: i64,
    subtask_id: i64,
) -> laravel::Result<()> {
    create!(AgentMessageRecord {
        firm_id: firm_id,
        session_id,
        run_id: run_id,
        subtask_id: Some(subtask_id),
        role: "subagent".to_string(),
        content_encrypted: "ok".to_string(),
        provider: Some("fake".to_string()),
        model: Some("=formula-model".to_string()),
        tier: Some("fast".to_string()),
        finish_reason: Some("completed".to_string()),
        total_tokens: Some(50),
        latency_ms: Some(12),
        request_id: Some("req-export-1".to_string()),
        created_at: laravel::now().timestamp(),
    })
    .await?;
    Ok(())
}

/// A subagent message with a formula-like model name, plus a tool call touching the case.
async fn seed_export_trail(firm_id: i64, session: &AgentSession, run: &AgentRun, case_id: i64) -> laravel::Result<()> {
    let subtask = create!(AgentSubtask {
        firm_id: firm_id,
        run_id: run.id,
        agent_type: "processo".to_string(),
        status: "done".to_string(),
        objective_encrypted: "Ler caso".to_string(),
        steps_used: 1,
        tokens_used: 50,
    })
    .await?;
    seed_formula_model_message(firm_id, session.id, run.id, subtask.id).await?;
    let tc = create!(AgentToolCall {
        firm_id: firm_id,
        run_id: run.id,
        subtask_id: subtask.id,
        tool_name: "get_case_summary".to_string(),
        argument_ids_json: json!({ "legal_case_id": case_id }).to_string(),
        cited_refs_json: Some(json!([format!("processo:{case_id}")]).to_string()),
        outcome: "ok".to_string(),
        result_encrypted: Some("{}".to_string()),
        created_at: laravel::now().timestamp(),
    })
    .await?;
    create!(AgentToolCallCase {
        firm_id: firm_id,
        tool_call_id: tc.id,
        run_id: run.id,
        legal_case_id: case_id,
        created_at: laravel::now().timestamp(),
    })
    .await?;
    Ok(())
}

/// Fetches an export and checks the status and the `no-store` cache header.
async fn export_body(app: &Application, url: &str, user: &User) -> String {
    let response = app.get(url).acting_as(user).await;
    response
        .assert_status(200)
        .assert_header("cache-control", "private, no-store");
    response.text().to_owned()
}

async fn assert_export_logs(
    firm_id: i64,
    admin: &User,
    owner: &User,
    run: &AgentRun,
    session_id: i64,
) -> laravel::Result<()> {
    let export_logs = ActivityLog::query()
        .filter(
            ActivityLog::firm_id.eq(firm_id)
                & ActivityLog::user_id.eq(admin.id)
                & ActivityLog::action.eq("agent_run.audit_exported")
                & ActivityLog::subject_id.eq(run.id),
        )
        .order_by(ActivityLog::id.asc())
        .get()
        .await?;
    assert_eq!(export_logs.len(), 2);
    let mut formats: Vec<String> = export_logs
        .iter()
        .filter_map(|l| l.metadata["format"].as_str().map(str::to_string))
        .collect();
    formats.sort();
    assert_eq!(formats, vec!["csv".to_string(), "json".to_string()]);
    for log in &export_logs {
        let meta = log.metadata.to_string();
        assert!(!meta.contains("SEGREDO_PROMPT_DONO"));
        assert!(!meta.contains("SEGREDO_RESPOSTA_DONO"));
        assert_eq!(log.metadata["session_id"], session_id);
        assert_eq!(log.metadata["session_user_id"], owner.id);
        assert_eq!(log.metadata["run_id"], run.id);
    }
    Ok(())
}

async fn assert_json_exports(app: &Application, json_url: &str, (owner, admin): (&User, &User), case_ref: &str) {
    // Owner JSON includes decrypted prompt and answer.
    let owner_body = export_body(&app, json_url, owner).await;
    assert!(owner_body.contains("SEGREDO_PROMPT_DONO"));
    assert!(owner_body.contains("SEGREDO_RESPOSTA_DONO"));
    assert!(owner_body.contains("\"tier\": \"fast\""));
    assert!(owner_body.contains("\"latency_ms\": 12"));

    // Non-owner auditor JSON omits prompt and answer, and logs export.
    let auditor_body = export_body(&app, json_url, admin).await;
    assert!(!auditor_body.contains("SEGREDO_PROMPT_DONO"));
    assert!(!auditor_body.contains("SEGREDO_RESPOSTA_DONO"));
    assert!(auditor_body.contains("req-export-1"));
    assert!(auditor_body.contains(case_ref));
}

#[laravel::test]
async fn audit_exports_respect_ownership_and_csv_escaping(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let owner = seeded_user("autonomo@gammarogoncalves.com.br").await?;
    grant_agent_use(firm.id, &owner).await?;
    let case_row = create!(LegalCase::factory() {
        firm_id: firm.id,
        title: "Ação de Cobrança",
        responsible_user_id: Some(owner.id),
    })
    .await?;
    let (session, run) = seed_export_run(firm.id, &owner, case_row.id).await?;
    seed_export_trail(firm.id, &session, &run, case_row.id).await?;

    let json_url = format!("/erp/juridico/agentes/{}/runs/{}/auditoria.json", session.id, run.id);
    let csv_url = format!("/erp/juridico/agentes/{}/runs/{}/auditoria.csv", session.id, run.id);
    let case_ref = format!("processo:{}", case_row.id);

    assert_json_exports(&app, &json_url, (&owner, &admin), &case_ref).await;

    // Non-owner auditor CSV omits prompt and answer, and logs export too.
    export_body(&app, &csv_url, &admin).await;
    assert_export_logs(firm.id, &admin, &owner, &run, session.id).await?;

    // CSV never includes prompt or answer even for owner, and escapes leading '=' formula chars.
    let csv_body = export_body(&app, &csv_url, &owner).await;
    assert!(!csv_body.contains("SEGREDO_PROMPT_DONO"));
    assert!(!csv_body.contains("SEGREDO_RESPOSTA_DONO"));
    assert!(csv_body.contains("\"'=formula-model\""));
    assert!(csv_body.contains(&case_ref));

    Ok(())
}
