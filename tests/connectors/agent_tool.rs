use std::sync::Arc;

use app::models::connector::{ConnectorAuditLog, ConnectorConnection};
use app::models::{AgentRun, AgentSession, FirmUser};
use app::services::agent_runtime::{SubagentType, execute_run_with_connector};
use app::services::connectors::{
    ConnectorHttpMethod, ConnectorTransport, FakeConnectorTransport, NoNetworkConnectorTransport,
};
use app::services::member_removal;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::json;

use super::{Fixture, ScriptedConnectorAgentLlm, app_with_ms, enable_ms_for_firm, insert_ms_connection, setup_fixture};

/// Without a fake transport the connector fails closed and never reaches the network.
async fn assert_no_network_transport_fails_closed() {
    let no_net = NoNetworkConnectorTransport;
    let err = no_net
        .send(app::services::connectors::ConnectorHttpRequest {
            method: ConnectorHttpMethod::Get,
            url: "https://graph.microsoft.com/v1.0/me".to_string(),
            headers: Vec::new(),
            form_body: None,
            max_response_bytes: 1024,
        })
        .await
        .expect_err("no network in tests");
    assert!(matches!(err, app::services::connectors::ConnectorError::Transport(_)));
}

/// Queues the metadata-only drive search result for the agent's search tool.
fn push_drive_search(fake: &FakeConnectorTransport) {
    fake.push_json(
        ConnectorHttpMethod::Get,
        "https://graph.microsoft.com/v1.0/me/drive/root/search",
        200,
        json!({
            "value": [{
                "id": "ext-99",
                "name": "ContratoSigiloso.pdf",
                "size": 2048,
                "lastModifiedDateTime": "2026-12-05T12:00:00Z",
                "file": { "mimeType": "application/pdf" },
                "parentReference": { "driveId": "drv-main", "path": "/drive/root:/Contratos" }
            }]
        }),
    );
}

/// A queued session and run for lawyer_a that asks the agent to search OneDrive.
async fn create_queued_run(fx: &Fixture) -> laravel::Result<AgentRun> {
    let session = create!(AgentSession {
        firm_id: fx.firm_a.id,
        user_id: fx.lawyer_a.id,
        legal_case_id: None,
        title_encrypted: "Busca externa".to_string(),
    })
    .await?;
    let run = create!(AgentRun {
        firm_id: fx.firm_a.id,
        session_id: session.id,
        user_id: fx.lawyer_a.id,
        legal_case_id: None,
        status: "queued".to_string(),
        prompt_encrypted: "Procure ContratoSigiloso no OneDrive".to_string(),
        token_budget: 10_000,
        tokens_used: 0,
    })
    .await?;
    Ok(run)
}

/// Runs the agent until it pauses for plan approval, approves the plan, then runs it to completion.
async fn run_search_to_completion(
    fx: &Fixture,
    run: AgentRun,
    fake: &Arc<FakeConnectorTransport>,
    llm: &ScriptedConnectorAgentLlm,
) -> laravel::Result<()> {
    let paused = Box::pin(execute_run_with_connector(
        llm,
        &fx.lawyer_a,
        run,
        Arc::clone(fake) as Arc<dyn ConnectorTransport>,
    ))
    .await?;
    assert_eq!(paused.status, "aguardando_aprovacao");

    let mut approved_run = paused;
    update!(approved_run {
        status: "queued".to_string(),
        plan_approved_by_id: Some(fx.lawyer_a.id),
        plan_approved_at: Some(laravel::now().timestamp()),
    })
    .await?;
    let finished = Box::pin(execute_run_with_connector(
        llm,
        &fx.lawyer_a,
        approved_run,
        Arc::clone(fake) as Arc<dyn ConnectorTransport>,
    ))
    .await?;
    assert_eq!(finished.status, "completed");
    Ok(())
}

/// The search leaves one `agent_search` audit entry for lawyer_a.
async fn assert_agent_search_audited(fx: &Fixture) -> laravel::Result<()> {
    let search_logs = ConnectorAuditLog::query()
        .filter(
            ConnectorAuditLog::firm_id.eq(fx.firm_a.id)
                & ConnectorAuditLog::user_id.eq(fx.lawyer_a.id)
                & ConnectorAuditLog::event.eq("agent_search"),
        )
        .count()
        .await?;
    assert_eq!(search_logs, 1);
    Ok(())
}

/// Removing lawyer_a from the firm deletes their connector tokens.
async fn assert_member_removal_deletes_tokens(fx: &Fixture) -> laravel::Result<()> {
    let membership = FirmUser::query()
        .filter(FirmUser::firm_id.eq(fx.firm_a.id) & FirmUser::user_id.eq(fx.lawyer_a.id))
        .first()
        .await?
        .expect("membership");
    member_removal::remove(membership.user_id, &membership, &Default::default()).await?;
    assert_eq!(
        ConnectorConnection::query()
            .filter(ConnectorConnection::firm_id.eq(fx.firm_a.id) & ConnectorConnection::user_id.eq(fx.lawyer_a.id))
            .count()
            .await?,
        0
    );
    Ok(())
}

#[laravel::test(app = app_with_ms)]
async fn agent_tool_searches_metadata_only_and_never_hits_network_without_fake(_: Application) -> laravel::Result<()> {
    let mut fx = setup_fixture().await?;
    enable_ms_for_firm(&mut fx.firm_a, &fx.admin_a).await?;

    // Verify NoNetworkConnectorTransport fails closed
    assert_no_network_transport_fails_closed().await;

    // Connect lawyer_a
    insert_ms_connection(&fx, "tok-agent", "ref-agent").await?;

    let fake = Arc::new(FakeConnectorTransport::new());
    push_drive_search(&fake);

    let run = create_queued_run(&fx).await?;
    let llm = ScriptedConnectorAgentLlm::default();
    run_search_to_completion(&fx, run, &fake, &llm).await?;

    assert_agent_search_audited(&fx).await?;
    assert_member_removal_deletes_tokens(&fx).await?;

    let _ = SubagentType::Documentos;
    Ok(())
}
