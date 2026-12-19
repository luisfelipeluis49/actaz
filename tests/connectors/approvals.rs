use std::sync::Arc;

use laravel::stream::TryStreamExt as _;

use app::models::{AgentProposal, AgentRun, AgentSession, AgentSubtask, User, VaultDocument};
use app::services::connectors::{ConnectorHttpMethod, ConnectorTransport, FakeConnectorTransport};
use laravel::model::create;
use laravel::storage;
use laravel::testing::prelude::*;
use serde_json::json;

use super::{
    app_with_ms, create_run, create_session, create_subtask, enable_ms_for_firm, grant_agentes_usar,
    insert_ms_connection, post_proposal_action, sample_pdf, setup_fixture,
};

/// A pending `importar_arquivo_externo` proposal for `item_id`; the title is stored and echoed in the payload.
async fn create_import_proposal(
    session: &AgentSession,
    run: &AgentRun,
    subtask: &AgentSubtask,
    item_id: &str,
    title: &str,
) -> laravel::Result<AgentProposal> {
    let proposal = create!(AgentProposal {
        firm_id: run.firm_id,
        session_id: session.id,
        run_id: run.id,
        subtask_id: subtask.id,
        legal_case_id: None,
        agent_type: "documentos".to_string(),
        kind: "importar_arquivo_externo".to_string(),
        status: "pending".to_string(),
        title_encrypted: title.to_string(),
        payload_encrypted: json!({
            "drive_id": "drv1",
            "item_id": item_id,
            "title": title,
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

/// Queues the Graph metadata and content responses for an item without an eTag.
fn push_null_etag_item(fake: &FakeConnectorTransport, pdf: &[u8]) {
    fake.push_json(
        ConnectorHttpMethod::Get,
        "https://graph.microsoft.com/v1.0/drives/drv1/items/null-etag-pdf",
        200,
        json!({ "id": "null-etag-pdf", "name": "SemEtag.pdf", "size": pdf.len() }),
    );
    fake.push_bytes(
        ConnectorHttpMethod::Get,
        "https://graph.microsoft.com/v1.0/drives/drv1/items/null-etag-pdf/content",
        200,
        pdf.to_vec(),
    );
}

/// Swaps in a fake transport that serves the null-eTag item twice, once per concurrent approval.
fn install_null_etag_fake(app: &Application) {
    let fake = Arc::new(FakeConnectorTransport::new());
    app.swap_as(Arc::clone(&fake) as Arc<dyn ConnectorTransport>);
    let pdf_bytes = sample_pdf();
    for _ in 0..2 {
        push_null_etag_item(&fake, &pdf_bytes);
    }
}

fn assert_one_redirect_and_one_conflict(statuses: [u16; 2]) {
    assert!(
        statuses.contains(&302) || statuses.contains(&303),
        "expected one approval redirect, got {statuses:?}"
    );
    assert!(
        statuses.contains(&409),
        "expected one 409 conflict on concurrent approval, got {statuses:?}"
    );
}

/// Fires two approvals of the same proposal at once and returns both status codes.
async fn approve_concurrently(app: &Application, user: &User, session_id: i64, proposal_id: i64) -> [u16; 2] {
    let url = format!("/erp/juridico/agentes/{session_id}/propostas/{proposal_id}/aprovar");
    let (r1, r2) = tokio::join!(app.post(&url).acting_as(user), app.post(&url).acting_as(user),);
    [r1.status().as_u16(), r2.status().as_u16()]
}

#[laravel::test(app = app_with_ms)]
async fn two_concurrent_approvals_with_null_etag_produce_one_document(app: Application) -> laravel::Result<()> {
    Box::pin(async move {
        let mut fx = setup_fixture().await?;
        enable_ms_for_firm(&mut fx.firm_a, &fx.admin_a).await?;
        grant_agentes_usar().await?;
        insert_ms_connection(&fx, "tok-conc", "ref-conc").await?;

        let session = create_session(&fx, &fx.lawyer_a, "Concurrent").await?;
        let run = create_run(&fx, &session, &fx.lawyer_a, "Concurrent", false).await?;
        let subtask = create_subtask(&run, "Concurrent").await?;
        let proposal = create_import_proposal(&session, &run, &subtask, "null-etag-pdf", "Sem ETag").await?;

        install_null_etag_fake(&app);

        let statuses = approve_concurrently(&app, &fx.lawyer_a, session.id, proposal.id).await;
        assert_one_redirect_and_one_conflict(statuses);

        assert_eq!(
            VaultDocument::query()
                .filter(
                    VaultDocument::firm_id.eq(fx.firm_a.id)
                        & VaultDocument::external_item_id.eq(Some("null-etag-pdf".to_string()))
                )
                .count()
                .await?,
            1
        );

        Ok(())
    })
    .await
}

#[laravel::test(app = app_with_ms)]
async fn reject_then_approve_leaves_no_document_or_object(app: Application) -> laravel::Result<()> {
    Box::pin(async move {
        let mut fx = setup_fixture().await?;
        enable_ms_for_firm(&mut fx.firm_a, &fx.admin_a).await?;
        grant_agentes_usar().await?;

        let fake_disk = storage::fake(app::config::filesystems::VAULT_DISK)?;
        insert_ms_connection(&fx, "tok-rej", "ref-rej").await?;

        let session = create_session(&fx, &fx.lawyer_a, "Reject").await?;
        let run = create_run(&fx, &session, &fx.lawyer_a, "Reject", false).await?;
        let subtask = create_subtask(&run, "Reject").await?;
        let proposal = create_import_proposal(&session, &run, &subtask, "rej-pdf", "Rejeitado").await?;

        post_proposal_action(&app, &fx.lawyer_a, session.id, proposal.id, "rejeitar")
            .await
            .assert_redirect();

        let fake = Arc::new(FakeConnectorTransport::new());
        app.swap_as(Arc::clone(&fake) as Arc<dyn ConnectorTransport>);
        post_proposal_action(&app, &fx.lawyer_a, session.id, proposal.id, "aprovar")
            .await
            .assert_status(409);

        assert_eq!(
            VaultDocument::query()
                .filter(
                    VaultDocument::firm_id.eq(fx.firm_a.id)
                        & VaultDocument::external_item_id.eq(Some("rej-pdf".to_string()))
                )
                .count()
                .await?,
            0
        );
        assert!(fake_disk.all_files("").try_collect::<Vec<_>>().await?.is_empty());

        Ok(())
    })
    .await
}
