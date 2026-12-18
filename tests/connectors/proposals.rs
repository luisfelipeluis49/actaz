use std::sync::Arc;

use app::models::connector::{PROVIDER_MICROSOFT_365, STATUS_CONNECTED};
use app::models::{
    AgentProposal, AgentRun, AgentSession, AgentSubtask, LegalCase, Permission, ProfilePermission, VaultDocument,
};
use app::services::agent_runtime::SubagentType;
use app::services::agent_runtime::tools::{execute_tool_with_mode, read_only_tool_definitions_for};
use app::services::agents::ToolCall;
use app::services::connectors::{ConnectorHttpMethod, ConnectorTransport, FakeConnectorTransport};
use laravel::crypt;
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

use super::{ScriptedConnectorAgentLlm, app_with_ms, enable_ms_for_firm, profile_by_name, setup_fixture};

#[laravel::test(app = app_with_ms)]
async fn import_external_file_proposal_approval_idempotency_policies_cross_firm_and_auto_run(
    app: Application,
) -> laravel::Result<()> {
    Box::pin(async move {
        let mut fx = setup_fixture().await?;
    enable_ms_for_firm(&mut fx.firm_a, &fx.admin_a).await?;

    // Grant agentes.usar to AutonomousLawyer so lawyer_a owns the session
    let autonomous = profile_by_name("AutonomousLawyer").await?;
    if let Some(perm) = Permission::query()
        .filter(Permission::key.eq("agentes.usar"))
        .first()
        .await?
    {
        let exists = ProfilePermission::query()
            .filter(ProfilePermission::profile_id.eq(autonomous.id) & ProfilePermission::permission_id.eq(perm.id))
            .exists()
            .await?;
        if !exists {
            create!(ProfilePermission {
                profile_id: autonomous.id,
                permission_id: perm.id,
            })
            .await?;
        }
    }

    // 1. Not available to read-only / plan_auto_approved runs
    let read_only_names: Vec<String> = read_only_tool_definitions_for(SubagentType::Documentos)
        .into_iter()
        .map(|d| d.name)
        .collect();
    assert!(!read_only_names.contains(&"propose_import_external_file".to_string()));

    let session = create!(AgentSession {
        firm_id: fx.firm_a.id,
        user_id: fx.lawyer_a.id,
        legal_case_id: None,
        title_encrypted: "Proposta importação".to_string(),
    })
    .await?;
    let auto_run = create!(AgentRun {
        firm_id: fx.firm_a.id,
        session_id: session.id,
        user_id: fx.lawyer_a.id,
        legal_case_id: None,
        status: "running".to_string(),
        prompt_encrypted: "Auto run".to_string(),
        token_budget: 10_000,
        tokens_used: 0,
        plan_auto_approved: true,
    })
    .await?;
    let auto_subtask = create!(AgentSubtask {
        firm_id: fx.firm_a.id,
        run_id: auto_run.id,
        agent_type: "documentos".to_string(),
        status: "running".to_string(),
        objective_encrypted: "Propor".to_string(),
        steps_used: 0,
        tokens_used: 0,
    })
    .await?;
    let llm = ScriptedConnectorAgentLlm::default();
    let denied_auto = execute_tool_with_mode(
        &fx.lawyer_a,
        fx.firm_a.id,
        auto_run.id,
        auto_subtask.id,
        SubagentType::Documentos,
        None,
        &llm,
        "fake-emb",
        &ToolCall {
            id: "auto-1".to_string(),
            name: "propose_import_external_file".to_string(),
            arguments: json!({
                "drive_id": "drv1",
                "item_id": "prop-pdf",
                "title": "Contrato Proposto",
                "kind": "contract"
            }),
        },
        false,
    )
    .await?;
    assert_eq!(denied_auto.outcome, "denied");

    // 2. Normal run creates pending AgentProposal with kind = importar_arquivo_externo
    let run = create!(AgentRun {
        firm_id: fx.firm_a.id,
        session_id: session.id,
        user_id: fx.lawyer_a.id,
        legal_case_id: None,
        status: "running".to_string(),
        prompt_encrypted: "Manual run".to_string(),
        token_budget: 10_000,
        tokens_used: 0,
        plan_auto_approved: false,
    })
    .await?;
    let subtask = create!(AgentSubtask {
        firm_id: fx.firm_a.id,
        run_id: run.id,
        agent_type: "documentos".to_string(),
        status: "running".to_string(),
        objective_encrypted: "Propor".to_string(),
        steps_used: 0,
        tokens_used: 0,
    })
    .await?;

    let open_case = create!(LegalCase::factory() {
        firm_id: fx.firm_a.id,
        title: "Caso Aberto Proposta".to_string(),
        is_sealed: false,
    })
    .await?;

    let created = execute_tool_with_mode(
        &fx.lawyer_a,
        fx.firm_a.id,
        run.id,
        subtask.id,
        SubagentType::Documentos,
        Some(open_case.id),
        &llm,
        "fake-emb",
        &ToolCall {
            id: "prop-1".to_string(),
            name: "propose_import_external_file".to_string(),
            arguments: json!({
                "drive_id": "drv1",
                "item_id": "prop-pdf",
                "title": "Contrato Proposto",
                "kind": "contract",
                "legal_case_id": open_case.id
            }),
        },
        true,
    )
    .await?;
    assert_eq!(created.outcome, "ok");
    let proposal_id = created.result["proposal_id"].as_i64().expect("proposal_id");
    let proposal = AgentProposal::find_or_fail(proposal_id).await?;
    assert_eq!(proposal.kind, "importar_arquivo_externo");

    // 3. Cross-firm 404
    let res = app
        .post(format!(
            "/erp/juridico/agentes/{}/propostas/{proposal_id}/aprovar",
            session.id
        ))
        .acting_as(&fx.admin_b)
        .await;
    res.assert_status(404);

    // 4. Policy denial: user without conectores.usar cannot approve an external import proposal
    let no_perm_session = create!(AgentSession {
        firm_id: fx.firm_a.id,
        user_id: fx.no_perm_a.id,
        legal_case_id: None,
        title_encrypted: "Sem perm".to_string(),
    })
    .await?;
    let no_perm_run = create!(AgentRun {
        firm_id: fx.firm_a.id,
        session_id: no_perm_session.id,
        user_id: fx.no_perm_a.id,
        legal_case_id: None,
        status: "running".to_string(),
        prompt_encrypted: "No perm".to_string(),
        token_budget: 10_000,
        tokens_used: 0,
        plan_auto_approved: false,
    })
    .await?;
    let no_perm_subtask = create!(AgentSubtask {
        firm_id: fx.firm_a.id,
        run_id: no_perm_run.id,
        agent_type: "documentos".to_string(),
        status: "running".to_string(),
        objective_encrypted: "Propor".to_string(),
        steps_used: 0,
        tokens_used: 0,
    })
    .await?;
    let no_perm_prop = create!(AgentProposal {
        firm_id: fx.firm_a.id,
        session_id: no_perm_session.id,
        run_id: no_perm_run.id,
        subtask_id: no_perm_subtask.id,
        legal_case_id: None,
        agent_type: "documentos".to_string(),
        kind: "importar_arquivo_externo".to_string(),
        status: "pending".to_string(),
        title_encrypted: "Importar".to_string(),
        payload_encrypted: json!({
            "drive_id": "drv1",
            "item_id": "prop-pdf",
            "title": "Contrato",
            "kind": "contract",
            "legal_case_id": null,
            "contact_id": null
        })
        .to_string(),
        created_at: laravel::now().timestamp(),
        updated_at: laravel::now().timestamp(),
    })
    .await?;
    let res = app
        .post(format!(
            "/erp/juridico/agentes/{}/propostas/{}/aprovar",
            no_perm_session.id, no_perm_prop.id
        ))
        .acting_as(&fx.no_perm_a)
        .await;
    res.assert_status(403);

    // 5. Connect lawyer_a and test fail-closed no-network default first
    let enc_access = crypt::encrypt_string("tok-prop")?;
    let enc_refresh = crypt::encrypt_string("ref-prop")?;
    let future = laravel::now().timestamp() + std::time::Duration::from_secs(3600);
    db::query!(
        "INSERT INTO connector_connections (firm_id, user_id, provider, status, access_token_encrypted, refresh_token_encrypted, expires_at, scopes)
         VALUES ({fx.firm_a.id}, {fx.lawyer_a.id}, {PROVIDER_MICROSOFT_365}, {STATUS_CONNECTED}, {enc_access}, {enc_refresh}, {future}, 'Files.Read.All')"
    )
    .statement()
    .await?;

    // Without fake transport, NoNetworkConnectorTransport fails closed (never hits network)
    let res = app
        .post(format!(
            "/erp/juridico/agentes/{}/propostas/{proposal_id}/aprovar",
            session.id
        ))
        .acting_as(&fx.lawyer_a)
        .await;
    res.assert_redirect();
    assert_eq!(AgentProposal::find_or_fail(proposal_id).await?.status, "pending");

    // 6. With FakeConnectorTransport, approval imports once and is idempotent
    let fake = Arc::new(FakeConnectorTransport::new());
    app.swap_as(Arc::clone(&fake) as Arc<dyn ConnectorTransport>);

    let pdf_bytes = b"%PDF-1.4\n1 0 obj\n<<>>\nendobj\ntrailer\n<<>>\n%%EOF\n".to_vec();
    fake.push_json(
        ConnectorHttpMethod::Get,
        "https://graph.microsoft.com/v1.0/drives/drv1/items/prop-pdf",
        200,
        json!({ "id": "prop-pdf", "name": "Proposta.pdf", "eTag": "etag-prop-1", "size": pdf_bytes.len() }),
    );
    fake.push_bytes(
        ConnectorHttpMethod::Get,
        "https://graph.microsoft.com/v1.0/drives/drv1/items/prop-pdf/content",
        200,
        pdf_bytes.clone(),
    );

    let res = app
        .post(format!(
            "/erp/juridico/agentes/{}/propostas/{proposal_id}/aprovar",
            session.id
        ))
        .acting_as(&fx.lawyer_a)
        .await;
    res.assert_redirect_to(format!("/erp/juridico/agentes/{}", session.id));

    let approved = AgentProposal::find_or_fail(proposal_id).await?;
    assert_eq!(approved.status, "approved");
    assert_eq!(approved.executed_record_type.as_deref(), Some("VaultDocument"));
    let doc_id = approved.executed_record_id.expect("VaultDocument id");

    // Re-approving the same proposal returns 409 Conflict
    let res = app
        .post(format!(
            "/erp/juridico/agentes/{}/propostas/{proposal_id}/aprovar",
            session.id
        ))
        .acting_as(&fx.lawyer_a)
        .await;
    res.assert_status(409);

    // A second proposal (in a second run) for the same (drive_id, item_id, eTag) reuses the existing VaultDocument (idempotent)
    let run2 = create!(AgentRun {
        firm_id: fx.firm_a.id,
        session_id: session.id,
        user_id: fx.lawyer_a.id,
        legal_case_id: Some(open_case.id),
        status: "running".to_string(),
        prompt_encrypted: "Importar de novo".to_string(),
        token_budget: 10_000,
        tokens_used: 0,
    })
    .await?;
    let subtask2 = create!(AgentSubtask {
        firm_id: fx.firm_a.id,
        run_id: run2.id,
        agent_type: "documentos".to_string(),
        status: "running".to_string(),
        objective_encrypted: "Importar de novo".to_string(),
        steps_used: 0,
        tokens_used: 0,
    })
    .await?;
    let created2 = execute_tool_with_mode(
        &fx.lawyer_a,
        fx.firm_a.id,
        run2.id,
        subtask2.id,
        SubagentType::Documentos,
        Some(open_case.id),
        &llm,
        "fake-emb",
        &ToolCall {
            id: "prop-2".to_string(),
            name: "propose_import_external_file".to_string(),
            arguments: json!({
                "drive_id": "drv1",
                "item_id": "prop-pdf",
                "title": "Contrato Proposto",
                "kind": "contract",
                "legal_case_id": open_case.id
            }),
        },
        true,
    )
    .await?;
    let proposal2_id = created2.result["proposal_id"].as_i64().expect("proposal2_id");
    fake.push_json(
        ConnectorHttpMethod::Get,
        "https://graph.microsoft.com/v1.0/drives/drv1/items/prop-pdf",
        200,
        json!({ "id": "prop-pdf", "name": "Proposta.pdf", "eTag": "etag-prop-1", "size": pdf_bytes.len() }),
    );
    fake.push_bytes(
        ConnectorHttpMethod::Get,
        "https://graph.microsoft.com/v1.0/drives/drv1/items/prop-pdf/content",
        200,
        pdf_bytes,
    );
    let res = app
        .post(format!(
            "/erp/juridico/agentes/{}/propostas/{proposal2_id}/aprovar",
            session.id
        ))
        .acting_as(&fx.lawyer_a)
        .await;
    res.assert_redirect_to(format!("/erp/juridico/agentes/{}", session.id));
    let approved2 = AgentProposal::find_or_fail(proposal2_id).await?;
    assert_eq!(approved2.executed_record_id, Some(doc_id));
    assert_eq!(
        VaultDocument::query()
            .filter(
                VaultDocument::firm_id.eq(fx.firm_a.id)
                    & VaultDocument::external_item_id.eq(Some("prop-pdf".to_string()))
            )
            .count()
            .await?,
        1
    );

    Ok(())
    })
    .await
}
