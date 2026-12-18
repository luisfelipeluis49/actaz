use std::sync::Arc;

use laravel::stream::TryStreamExt as _;

use app::models::connector::{PROVIDER_MICROSOFT_365, STATUS_CONNECTED};
use app::models::{AgentProposal, AgentRun, AgentSession, AgentSubtask, Permission, ProfilePermission, VaultDocument};
use app::services::connectors::{ConnectorHttpMethod, ConnectorTransport, FakeConnectorTransport};
use laravel::crypt;
use laravel::db;
use laravel::model::create;
use laravel::storage;
use laravel::testing::prelude::*;
use serde_json::json;

use super::{app_with_ms, enable_ms_for_firm, profile_by_name, setup_fixture};

#[laravel::test(app = app_with_ms)]
async fn two_concurrent_approvals_with_null_etag_produce_one_document(app: Application) -> laravel::Result<()> {
    Box::pin(async move {
        let mut fx = setup_fixture().await?;
        enable_ms_for_firm(&mut fx.firm_a, &fx.admin_a).await?;

        let autonomous = profile_by_name("AutonomousLawyer").await?;
        if let Some(perm) = Permission::query()
            .filter(Permission::key.eq("agentes.usar"))
            .first()
            .await?
        {
            let exists = ProfilePermission::query()
                .filter(
                    ProfilePermission::profile_id.eq(autonomous.id) & ProfilePermission::permission_id.eq(perm.id),
                )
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

        let enc_access = crypt::encrypt_string("tok-conc")?;
        let enc_refresh = crypt::encrypt_string("ref-conc")?;
        let future = laravel::now().timestamp() + std::time::Duration::from_secs(3600);
        db::query!(
            "INSERT INTO connector_connections (firm_id, user_id, provider, status, access_token_encrypted, refresh_token_encrypted, expires_at, scopes)
             VALUES ({fx.firm_a.id}, {fx.lawyer_a.id}, {PROVIDER_MICROSOFT_365}, {STATUS_CONNECTED}, {enc_access}, {enc_refresh}, {future}, 'Files.Read.All')"
        )
        .statement()
        .await?;

        let session = create!(AgentSession {
            firm_id: fx.firm_a.id,
            user_id: fx.lawyer_a.id,
            legal_case_id: None,
            title_encrypted: "Concurrent".to_string(),
        })
        .await?;
        let run = create!(AgentRun {
            firm_id: fx.firm_a.id,
            session_id: session.id,
            user_id: fx.lawyer_a.id,
            legal_case_id: None,
            status: "running".to_string(),
            prompt_encrypted: "Concurrent".to_string(),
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
            objective_encrypted: "Concurrent".to_string(),
            steps_used: 0,
            tokens_used: 0,
        })
        .await?;
        let proposal = create!(AgentProposal {
            firm_id: fx.firm_a.id,
            session_id: session.id,
            run_id: run.id,
            subtask_id: subtask.id,
            legal_case_id: None,
            agent_type: "documentos".to_string(),
            kind: "importar_arquivo_externo".to_string(),
            status: "pending".to_string(),
            title_encrypted: "Sem ETag".to_string(),
            payload_encrypted: json!({
                "drive_id": "drv1",
                "item_id": "null-etag-pdf",
                "title": "Sem ETag",
                "kind": "contract",
                "legal_case_id": null,
                "contact_id": null
            })
            .to_string(),
            created_at: laravel::now().timestamp(),
            updated_at: laravel::now().timestamp(),
        })
        .await?;

        let fake = Arc::new(FakeConnectorTransport::new());
        app.swap_as(Arc::clone(&fake) as Arc<dyn ConnectorTransport>);
        let pdf_bytes = b"%PDF-1.4\n1 0 obj\n<<>>\nendobj\ntrailer\n<<>>\n%%EOF\n".to_vec();
        for _ in 0..2 {
            fake.push_json(
                ConnectorHttpMethod::Get,
                "https://graph.microsoft.com/v1.0/drives/drv1/items/null-etag-pdf",
                200,
                json!({ "id": "null-etag-pdf", "name": "SemEtag.pdf", "size": pdf_bytes.len() }),
            );
            fake.push_bytes(
                ConnectorHttpMethod::Get,
                "https://graph.microsoft.com/v1.0/drives/drv1/items/null-etag-pdf/content",
                200,
                pdf_bytes.clone(),
            );
        }

        let url = format!("/erp/juridico/agentes/{}/propostas/{}/aprovar", session.id, proposal.id);
        let (r1, r2) = tokio::join!(
            app.post(&url).acting_as(&fx.lawyer_a),
            app.post(&url).acting_as(&fx.lawyer_a),
        );
        let statuses = [r1.status().as_u16(), r2.status().as_u16()];
        assert!(
            statuses.contains(&302) || statuses.contains(&303),
            "expected one approval redirect, got {statuses:?}"
        );
        assert!(
            statuses.contains(&409),
            "expected one 409 conflict on concurrent approval, got {statuses:?}"
        );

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

        let autonomous = profile_by_name("AutonomousLawyer").await?;
        if let Some(perm) = Permission::query()
            .filter(Permission::key.eq("agentes.usar"))
            .first()
            .await?
        {
            let exists = ProfilePermission::query()
                .filter(
                    ProfilePermission::profile_id.eq(autonomous.id) & ProfilePermission::permission_id.eq(perm.id),
                )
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

        let fake_disk = storage::fake(app::config::filesystems::VAULT_DISK)?;
        let enc_access = crypt::encrypt_string("tok-rej")?;
        let enc_refresh = crypt::encrypt_string("ref-rej")?;
        let future = laravel::now().timestamp() + std::time::Duration::from_secs(3600);
        db::query!(
            "INSERT INTO connector_connections (firm_id, user_id, provider, status, access_token_encrypted, refresh_token_encrypted, expires_at, scopes)
             VALUES ({fx.firm_a.id}, {fx.lawyer_a.id}, {PROVIDER_MICROSOFT_365}, {STATUS_CONNECTED}, {enc_access}, {enc_refresh}, {future}, 'Files.Read.All')"
        )
        .statement()
        .await?;

        let session = create!(AgentSession {
            firm_id: fx.firm_a.id,
            user_id: fx.lawyer_a.id,
            legal_case_id: None,
            title_encrypted: "Reject".to_string(),
        })
        .await?;
        let run = create!(AgentRun {
            firm_id: fx.firm_a.id,
            session_id: session.id,
            user_id: fx.lawyer_a.id,
            legal_case_id: None,
            status: "running".to_string(),
            prompt_encrypted: "Reject".to_string(),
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
            objective_encrypted: "Reject".to_string(),
            steps_used: 0,
            tokens_used: 0,
        })
        .await?;
        let proposal = create!(AgentProposal {
            firm_id: fx.firm_a.id,
            session_id: session.id,
            run_id: run.id,
            subtask_id: subtask.id,
            legal_case_id: None,
            agent_type: "documentos".to_string(),
            kind: "importar_arquivo_externo".to_string(),
            status: "pending".to_string(),
            title_encrypted: "Rejeitado".to_string(),
            payload_encrypted: json!({
                "drive_id": "drv1",
                "item_id": "rej-pdf",
                "title": "Rejeitado",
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
                "/erp/juridico/agentes/{}/propostas/{}/rejeitar",
                session.id, proposal.id
            ))
            .acting_as(&fx.lawyer_a)
            .await;
        res.assert_redirect();

        let fake = Arc::new(FakeConnectorTransport::new());
        app.swap_as(Arc::clone(&fake) as Arc<dyn ConnectorTransport>);
        let res = app
            .post(format!(
                "/erp/juridico/agentes/{}/propostas/{}/aprovar",
                session.id, proposal.id
            ))
            .acting_as(&fx.lawyer_a)
            .await;
        res.assert_status(409);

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
