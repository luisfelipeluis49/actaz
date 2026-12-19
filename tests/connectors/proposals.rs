use std::sync::Arc;

use app::models::{AgentProposal, AgentRun, AgentSession, AgentSubtask, LegalCase, VaultDocument};
use app::services::agent_runtime::SubagentType;
use app::services::agent_runtime::tools::{
    ToolExecutionOutput, execute_tool_with_mode, read_only_tool_definitions_for,
};
use app::services::agents::ToolCall;
use app::services::connectors::{ConnectorHttpMethod, ConnectorTransport, FakeConnectorTransport};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

use super::{
    Fixture, ScriptedConnectorAgentLlm, app_with_ms, create_run, create_session, create_subtask, enable_ms_for_firm,
    grant_agentes_usar, insert_ms_connection, post_proposal_action, sample_pdf, setup_fixture,
};

/// Runs the `propose_import_external_file` tool for lawyer_a, scoped to `case_id`, with proposals allowed.
async fn execute_import_proposal(
    fx: &Fixture,
    run: &AgentRun,
    subtask: &AgentSubtask,
    llm: &ScriptedConnectorAgentLlm,
    case_id: i64,
    call_id: &str,
) -> laravel::Result<ToolExecutionOutput> {
    let call = ToolCall {
        id: call_id.to_string(),
        name: "propose_import_external_file".to_string(),
        arguments: json!({
            "drive_id": "drv1",
            "item_id": "prop-pdf",
            "title": "Contrato Proposto",
            "kind": "contract",
            "legal_case_id": case_id
        }),
    };
    execute_tool_with_mode(
        &fx.lawyer_a,
        fx.firm_a.id,
        run.id,
        subtask.id,
        SubagentType::Documentos,
        Some(case_id),
        llm,
        "fake-emb",
        &call,
        true,
    )
    .await
}

fn assert_import_tool_not_read_only() {
    let read_only_names: Vec<String> = read_only_tool_definitions_for(SubagentType::Documentos)
        .into_iter()
        .map(|d| d.name)
        .collect();
    assert!(!read_only_names.contains(&"propose_import_external_file".to_string()));
}

/// An auto-approved run may not create the import proposal.
async fn assert_auto_run_denies_import(
    fx: &Fixture,
    session: &AgentSession,
    llm: &ScriptedConnectorAgentLlm,
) -> laravel::Result<()> {
    let auto_run = create_run(fx, session, &fx.lawyer_a, "Auto run", true).await?;
    let auto_subtask = create_subtask(&auto_run, "Propor").await?;
    let denied_auto = execute_tool_with_mode(
        &fx.lawyer_a,
        fx.firm_a.id,
        auto_run.id,
        auto_subtask.id,
        SubagentType::Documentos,
        None,
        llm,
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
    Ok(())
}

/// A manual run creates a pending `importar_arquivo_externo` proposal, returned by id.
async fn propose_manual_import(
    fx: &Fixture,
    session: &AgentSession,
    llm: &ScriptedConnectorAgentLlm,
    open_case: &LegalCase,
) -> laravel::Result<i64> {
    let run = create_run(fx, session, &fx.lawyer_a, "Manual run", false).await?;
    let subtask = create_subtask(&run, "Propor").await?;
    let created = execute_import_proposal(fx, &run, &subtask, llm, open_case.id, "prop-1").await?;
    assert_eq!(created.outcome, "ok");
    let proposal_id = created.result["proposal_id"].as_i64().expect("proposal_id");
    let proposal = AgentProposal::find_or_fail(proposal_id).await?;
    assert_eq!(proposal.kind, "importar_arquivo_externo");
    Ok(proposal_id)
}

async fn create_no_perm_proposal(
    fx: &Fixture,
    session: &AgentSession,
    run: &AgentRun,
    subtask: &AgentSubtask,
) -> laravel::Result<AgentProposal> {
    let proposal = create!(AgentProposal {
        firm_id: fx.firm_a.id,
        session_id: session.id,
        run_id: run.id,
        subtask_id: subtask.id,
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
    Ok(proposal)
}

/// A user without conectores.usar cannot approve an external import proposal.
async fn assert_no_perm_user_cannot_approve(app: &Application, fx: &Fixture) -> laravel::Result<()> {
    let session = create_session(fx, &fx.no_perm_a, "Sem perm").await?;
    let run = create_run(fx, &session, &fx.no_perm_a, "No perm", false).await?;
    let subtask = create_subtask(&run, "Propor").await?;
    let proposal = create_no_perm_proposal(fx, &session, &run, &subtask).await?;
    post_proposal_action(app, &fx.no_perm_a, session.id, proposal.id, "aprovar")
        .await
        .assert_status(403);
    Ok(())
}

fn push_prop_pdf(fake: &FakeConnectorTransport, pdf: &[u8]) {
    fake.push_json(
        ConnectorHttpMethod::Get,
        "https://graph.microsoft.com/v1.0/drives/drv1/items/prop-pdf",
        200,
        json!({ "id": "prop-pdf", "name": "Proposta.pdf", "eTag": "etag-prop-1", "size": pdf.len() }),
    );
    fake.push_bytes(
        ConnectorHttpMethod::Get,
        "https://graph.microsoft.com/v1.0/drives/drv1/items/prop-pdf/content",
        200,
        pdf.to_vec(),
    );
}

/// Connects lawyer_a, checks the fail-closed no-network path, then approves once with the fake transport.
/// Returns the fake (for later pushes) and the imported document id.
async fn approve_import_once(
    app: &Application,
    fx: &Fixture,
    session: &AgentSession,
    proposal_id: i64,
) -> laravel::Result<(Arc<FakeConnectorTransport>, i64)> {
    insert_ms_connection(fx, "tok-prop", "ref-prop").await?;

    // Without fake transport, NoNetworkConnectorTransport fails closed (never hits network)
    post_proposal_action(app, &fx.lawyer_a, session.id, proposal_id, "aprovar")
        .await
        .assert_redirect();
    assert_eq!(AgentProposal::find_or_fail(proposal_id).await?.status, "pending");

    let fake = Arc::new(FakeConnectorTransport::new());
    app.swap_as(Arc::clone(&fake) as Arc<dyn ConnectorTransport>);
    push_prop_pdf(&fake, &sample_pdf());

    post_proposal_action(app, &fx.lawyer_a, session.id, proposal_id, "aprovar")
        .await
        .assert_redirect_to(format!("/erp/juridico/agentes/{}", session.id));

    let approved = AgentProposal::find_or_fail(proposal_id).await?;
    assert_eq!(approved.status, "approved");
    assert_eq!(approved.executed_record_type.as_deref(), Some("VaultDocument"));
    let doc_id = approved.executed_record_id.expect("VaultDocument id");

    // Re-approving the same proposal returns 409 Conflict
    post_proposal_action(app, &fx.lawyer_a, session.id, proposal_id, "aprovar")
        .await
        .assert_status(409);
    Ok((fake, doc_id))
}

/// A second run of the same proposal must reuse the existing VaultDocument for the same
/// (drive_id, item_id, eTag).
async fn reimport_reuses_document(
    app: &Application,
    fx: &Fixture,
    session: &AgentSession,
    open_case: &LegalCase,
    llm: &ScriptedConnectorAgentLlm,
    fake: &FakeConnectorTransport,
    doc_id: i64,
) -> laravel::Result<()> {
    let run2 = create_second_run(fx, session, open_case).await?;
    let subtask2 = create_subtask(&run2, "Importar de novo").await?;
    let created2 = execute_import_proposal(fx, &run2, &subtask2, llm, open_case.id, "prop-2").await?;
    let proposal2_id = created2.result["proposal_id"].as_i64().expect("proposal2_id");
    push_prop_pdf(fake, &sample_pdf());
    post_proposal_action(app, &fx.lawyer_a, session.id, proposal2_id, "aprovar")
        .await
        .assert_redirect_to(format!("/erp/juridico/agentes/{}", session.id));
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
}

async fn create_open_case(fx: &Fixture) -> laravel::Result<LegalCase> {
    let case = create!(LegalCase::factory() {
        firm_id: fx.firm_a.id,
        title: "Caso Aberto Proposta".to_string(),
        is_sealed: false,
    })
    .await?;
    Ok(case)
}

async fn create_second_run(fx: &Fixture, session: &AgentSession, open_case: &LegalCase) -> laravel::Result<AgentRun> {
    let run = create!(AgentRun {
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
    Ok(run)
}

#[laravel::test(app = app_with_ms)]
async fn import_external_file_proposal_approval_idempotency_policies_cross_firm_and_auto_run(
    app: Application,
) -> laravel::Result<()> {
    Box::pin(async move {
        let mut fx = setup_fixture().await?;
        enable_ms_for_firm(&mut fx.firm_a, &fx.admin_a).await?;
        grant_agentes_usar().await?;

        // 1. Not available to read-only / plan_auto_approved runs
        assert_import_tool_not_read_only();

        let session = create_session(&fx, &fx.lawyer_a, "Proposta importação").await?;
        let llm = ScriptedConnectorAgentLlm::default();
        assert_auto_run_denies_import(&fx, &session, &llm).await?;

        // 2. Normal run creates pending AgentProposal with kind = importar_arquivo_externo
        let open_case = create_open_case(&fx).await?;
        let proposal_id = propose_manual_import(&fx, &session, &llm, &open_case).await?;

        // 3. Cross-firm 404
        post_proposal_action(&app, &fx.admin_b, session.id, proposal_id, "aprovar")
            .await
            .assert_status(404);

        // 4. Policy denial: user without conectores.usar cannot approve an external import proposal
        assert_no_perm_user_cannot_approve(&app, &fx).await?;

        // 5. to 6. Connect, fail closed without transport, then approve once and stay idempotent
        let (fake, doc_id) = approve_import_once(&app, &fx, &session, proposal_id).await?;

        // A second proposal (in a second run) for the same (drive_id, item_id, eTag) reuses the document
        reimport_reuses_document(&app, &fx, &session, &open_case, &llm, &fake, doc_id).await?;

        Ok(())
    })
    .await
}
