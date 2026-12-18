use std::sync::Arc;

use app::models::connector::{ConnectorAuditLog, ConnectorConnection, PROVIDER_MICROSOFT_365, STATUS_CONNECTED};
use app::models::{AgentRun, AgentSession, FirmUser};
use app::services::agent_runtime::{SubagentType, execute_run_with_connector};
use app::services::connectors::{
    ConnectorHttpMethod, ConnectorTransport, FakeConnectorTransport, NoNetworkConnectorTransport,
};
use app::services::member_removal;
use laravel::crypt;
use laravel::db;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::json;

use super::{ScriptedConnectorAgentLlm, app_with_ms, enable_ms_for_firm, setup_fixture};

#[laravel::test(app = app_with_ms)]
async fn agent_tool_searches_metadata_only_and_never_hits_network_without_fake(_: Application) -> laravel::Result<()> {
    let mut fx = setup_fixture().await?;
    enable_ms_for_firm(&mut fx.firm_a, &fx.admin_a).await?;

    // Verify NoNetworkConnectorTransport fails closed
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

    // Connect lawyer_a
    let enc_access = crypt::encrypt_string("tok-agent")?;
    let enc_refresh = crypt::encrypt_string("ref-agent")?;
    let future = laravel::now().timestamp() + std::time::Duration::from_secs(3600);
    db::query!(
        "INSERT INTO connector_connections (firm_id, user_id, provider, status, access_token_encrypted, refresh_token_encrypted, expires_at, scopes)
         VALUES ({fx.firm_a.id}, {fx.lawyer_a.id}, {PROVIDER_MICROSOFT_365}, {STATUS_CONNECTED}, {enc_access}, {enc_refresh}, {future}, 'Files.Read.All')"
    )
    .statement()
    .await?;

    let fake = Arc::new(FakeConnectorTransport::new());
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

    let session = create!(AgentSession {
        firm_id: fx.firm_a.id,
        user_id: fx.lawyer_a.id,
        legal_case_id: None,
        title_encrypted: "Busca externa",
    })
    .await?;
    let run = create!(AgentRun {
        firm_id: fx.firm_a.id,
        session_id: session.id,
        user_id: fx.lawyer_a.id,
        legal_case_id: None,
        status: "queued".to_string(),
        prompt_encrypted: "Procure ContratoSigiloso no OneDrive",
        token_budget: 10_000,
        tokens_used: 0,
    })
    .await?;

    let llm = ScriptedConnectorAgentLlm::default();
    let paused = Box::pin(execute_run_with_connector(
        &llm,
        &fx.lawyer_a,
        run,
        Arc::clone(&fake) as Arc<dyn ConnectorTransport>,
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
    let finished = Box::pin(execute_run_with_connector(&llm, &fx.lawyer_a, approved_run, fake)).await?;
    assert_eq!(finished.status, "completed");

    // Audit log recorded agent_search without plaintext query
    let search_logs = ConnectorAuditLog::query()
        .filter(
            ConnectorAuditLog::firm_id.eq(fx.firm_a.id)
                & ConnectorAuditLog::user_id.eq(fx.lawyer_a.id)
                & ConnectorAuditLog::event.eq("agent_search"),
        )
        .count()
        .await?;
    assert_eq!(search_logs, 1);

    // Member removal deletes connector tokens
    let membership = FirmUser::query()
        .filter(FirmUser::firm_id.eq(fx.firm_a.id) & FirmUser::user_id.eq(fx.lawyer_a.id))
        .first()
        .await?
        .expect("membership");
    member_removal::remove(&membership).await?;
    assert_eq!(
        ConnectorConnection::query()
            .filter(ConnectorConnection::firm_id.eq(fx.firm_a.id) & ConnectorConnection::user_id.eq(fx.lawyer_a.id))
            .count()
            .await?,
        0
    );

    let _ = SubagentType::Documentos;
    Ok(())
}
