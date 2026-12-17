use super::setup_firm_and_admin;
use app::models::{
    ActivityLog, AgentMessageRecord, AgentRun, AgentSession, AgentSubtask, AgentToolCall, AgentToolCallCase, Firm,
    FirmUser, LegalCase, Permission, Profile, ProfilePermission, User,
};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

#[laravel::test]
async fn audit_view_permissions_access_logging_and_cross_firm_isolation(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let owner = User::query()
        .filter(User::email.eq("autonomo@gammarogoncalves.com.br"))
        .first()
        .await?
        .expect("autonomo");
    let other_user = User::query()
        .filter(User::email.eq("colaborador@gammarogoncalves.com.br"))
        .first()
        .await?
        .expect("collaborator");

    let use_perm = Permission::query()
        .filter(Permission::key.eq("agentes.usar"))
        .first()
        .await?
        .expect("agentes.usar");
    let owner_membership = FirmUser::query()
        .filter(FirmUser::firm_id.eq(firm.id) & FirmUser::user_id.eq(owner.id))
        .first()
        .await?
        .expect("owner membership");
    create!(ProfilePermission {
        profile_id: owner_membership.profile_id,
        permission_id: use_perm.id,
    })
    .await?;

    let session = create!(AgentSession {
        firm_id: firm.id,
        user_id: owner.id,
        legal_case_id: None,
        title_encrypted: "Pergunta sigilosa do proprietário".to_string(),
    })
    .await?;
    let run = create!(AgentRun {
        firm_id: firm.id,
        session_id: session.id,
        user_id: owner.id,
        legal_case_id: None,
        status: "completed".to_string(),
        prompt_encrypted: "Prompt confidencial do dono".to_string(),
        plan_json_encrypted: Some(
            serde_json::json!([{"agent_type":"processo","objective":"Objetivo confidencial do dono"}]).to_string(),
        ),
        answer_encrypted: Some("Resposta confidencial [sem fonte vinculada]".to_string()),
        citations_json_encrypted: Some(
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
            .to_string(),
        ),
        token_budget: 10_000,
        tokens_used: 42,
    })
    .await?;
    let audit_subtask = create!(AgentSubtask {
        firm_id: firm.id,
        run_id: run.id,
        agent_type: "processo".to_string(),
        status: "done".to_string(),
        objective_encrypted: "Objetivo confidencial do dono".to_string(),
        steps_used: 1,
        tokens_used: 10,
    })
    .await?;
    create!(AgentToolCall {
        firm_id: firm.id,
        run_id: run.id,
        subtask_id: audit_subtask.id,
        tool_name: "buscar_documentos".to_string(),
        argument_ids_json: "{}".to_string(),
        cited_refs_json: Some(r#"["documento:99"]"#.to_string()),
        outcome: "ok".to_string(),
        result_encrypted: None::<String>,
        created_at: laravel::now().timestamp(),
    })
    .await?;

    let audit_url = format!("/erp/juridico/agentes/{}/auditoria", session.id);
    let json_url = format!("/erp/juridico/agentes/{}/runs/{}/auditoria.json", session.id, run.id);
    let csv_url = format!("/erp/juridico/agentes/{}/runs/{}/auditoria.csv", session.id, run.id);

    // Owner sees own audit view with private, no-store cache-control.
    app.get(&audit_url)
        .acting_as(&owner)
        .await
        .assert_status(200)
        .assert_header("cache-control", "private, no-store");

    // Other user in same firm without `agentes.auditar` gets 404 on audit view and exports.
    app.get(&audit_url).acting_as(&other_user).await.assert_status(404);
    app.get(&json_url).acting_as(&other_user).await.assert_status(404);
    app.get(&csv_url).acting_as(&other_user).await.assert_status(404);

    // Admin (has `agentes.auditar`) sees other user's session audit view and access is logged (IDs only).
    // Non-owner HTML/Inertia payload must NOT leak prompt, answer, or plan objectives (A2).
    let audit_html = app
        .get(&audit_url)
        .acting_as(&admin)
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
            ActivityLog::firm_id.eq(firm.id)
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

    // Cross-firm user (even with Administrator role in another firm) gets 404.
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
    app.get(&audit_url).acting_as(&outsider).await.assert_status(404);
    app.get(&json_url).acting_as(&outsider).await.assert_status(404);
    app.get(&csv_url).acting_as(&outsider).await.assert_status(404);

    Ok(())
}

#[laravel::test]
async fn audit_exports_respect_ownership_and_csv_escaping(app: Application) -> laravel::Result<()> {
    let (firm, admin, _) = setup_firm_and_admin().await?;
    let owner = User::query()
        .filter(User::email.eq("autonomo@gammarogoncalves.com.br"))
        .first()
        .await?
        .expect("autonomo");

    let use_perm = Permission::query()
        .filter(Permission::key.eq("agentes.usar"))
        .first()
        .await?
        .expect("agentes.usar");
    let owner_membership = FirmUser::query()
        .filter(FirmUser::firm_id.eq(firm.id) & FirmUser::user_id.eq(owner.id))
        .first()
        .await?
        .expect("owner membership");
    create!(ProfilePermission {
        profile_id: owner_membership.profile_id,
        permission_id: use_perm.id,
    })
    .await?;

    let case_row = create!(LegalCase::factory() {
        firm_id: firm.id,
        title: "Ação de Cobrança",
        responsible_user_id: Some(owner.id),
    })
    .await?;

    let session = create!(AgentSession {
        firm_id: firm.id,
        user_id: owner.id,
        legal_case_id: Some(case_row.id),
        title_encrypted: "Sessão Export".to_string(),
    })
    .await?;
    let run = create!(AgentRun {
        firm_id: firm.id,
        session_id: session.id,
        user_id: owner.id,
        legal_case_id: Some(case_row.id),
        status: "completed".to_string(),
        prompt_encrypted: "SEGREDO_PROMPT_DONO".to_string(),
        answer_encrypted: Some(format!("SEGREDO_RESPOSTA_DONO [processo:{}]", case_row.id)),
        citations_json_encrypted: Some(
            json!({
                "citations": [{
                    "ref_key": format!("processo:{}", case_row.id),
                    "kind": "processo",
                    "id": case_row.id,
                    "label": "Processo",
                    "href": format!("/erp/juridico/cases/{}", case_row.id),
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
    let subtask = create!(AgentSubtask {
        firm_id: firm.id,
        run_id: run.id,
        agent_type: "processo".to_string(),
        status: "done".to_string(),
        objective_encrypted: "Ler caso".to_string(),
        steps_used: 1,
        tokens_used: 50,
    })
    .await?;
    create!(AgentMessageRecord {
        firm_id: firm.id,
        session_id: session.id,
        run_id: run.id,
        subtask_id: Some(subtask.id),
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
    let tc = create!(AgentToolCall {
        firm_id: firm.id,
        run_id: run.id,
        subtask_id: subtask.id,
        tool_name: "get_case_summary".to_string(),
        argument_ids_json: json!({ "legal_case_id": case_row.id }).to_string(),
        cited_refs_json: Some(json!([format!("processo:{}", case_row.id)]).to_string()),
        outcome: "ok".to_string(),
        result_encrypted: Some("{}".to_string()),
        created_at: laravel::now().timestamp(),
    })
    .await?;
    create!(AgentToolCallCase {
        firm_id: firm.id,
        tool_call_id: tc.id,
        run_id: run.id,
        legal_case_id: case_row.id,
        created_at: laravel::now().timestamp(),
    })
    .await?;

    let json_url = format!("/erp/juridico/agentes/{}/runs/{}/auditoria.json", session.id, run.id);
    let csv_url = format!("/erp/juridico/agentes/{}/runs/{}/auditoria.csv", session.id, run.id);

    // Owner JSON includes decrypted prompt and answer.
    let owner_json = app.get(&json_url).acting_as(&owner).await;
    owner_json
        .assert_status(200)
        .assert_header("cache-control", "private, no-store");
    let owner_body = owner_json.text().to_owned();
    assert!(owner_body.contains("SEGREDO_PROMPT_DONO"));
    assert!(owner_body.contains("SEGREDO_RESPOSTA_DONO"));
    assert!(owner_body.contains("\"tier\": \"fast\""));
    assert!(owner_body.contains("\"latency_ms\": 12"));

    // Non-owner auditor JSON omits prompt and answer, and logs export.
    let auditor_json = app.get(&json_url).acting_as(&admin).await;
    auditor_json
        .assert_status(200)
        .assert_header("cache-control", "private, no-store");
    let auditor_body = auditor_json.text().to_owned();
    assert!(!auditor_body.contains("SEGREDO_PROMPT_DONO"));
    assert!(!auditor_body.contains("SEGREDO_RESPOSTA_DONO"));
    assert!(auditor_body.contains("req-export-1"));
    assert!(auditor_body.contains(&format!("processo:{}", case_row.id)));

    // Non-owner auditor CSV omits prompt and answer, and logs export too.
    let auditor_csv = app.get(&csv_url).acting_as(&admin).await;
    auditor_csv
        .assert_status(200)
        .assert_header("cache-control", "private, no-store");

    let export_logs = ActivityLog::query()
        .filter(
            ActivityLog::firm_id.eq(firm.id)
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
        assert_eq!(log.metadata["session_id"], session.id);
        assert_eq!(log.metadata["session_user_id"], owner.id);
        assert_eq!(log.metadata["run_id"], run.id);
    }

    // CSV never includes prompt or answer even for owner, and escapes leading '=' formula chars.
    let owner_csv = app.get(&csv_url).acting_as(&owner).await;
    owner_csv
        .assert_status(200)
        .assert_header("cache-control", "private, no-store");
    let csv_body = owner_csv.text().to_owned();
    assert!(!csv_body.contains("SEGREDO_PROMPT_DONO"));
    assert!(!csv_body.contains("SEGREDO_RESPOSTA_DONO"));
    assert!(csv_body.contains("\"'=formula-model\""));
    assert!(csv_body.contains(&format!("processo:{}", case_row.id)));

    Ok(())
}
