use std::sync::{Arc, Mutex};

use laravel::stream::TryStreamExt as _;

use app::config::services::MicrosoftConnector;
use app::models::connector::{
    ConnectorAuditLog, ConnectorConnection, PROVIDER_MICROSOFT_365, STATUS_CONNECTED, STATUS_RECONNECT_REQUIRED,
    USE_CONNECTORS_PERMISSION,
};
use app::models::{
    AgentProposal, AgentRun, AgentSession, AgentSubtask, Firm, FirmUser, LegalCase, Permission, Profile,
    ProfilePermission, User, VaultDocument, record_activity,
};
use app::seeders;
use app::services::agent_runtime::tools::{execute_tool_with_mode, read_only_tool_definitions_for};
use app::services::agent_runtime::{SubagentType, execute_run_with_connector};
use app::services::agents::{
    AgentCompletion, BoxFuture, CompletionRequest, Embedding, EmbeddingRequest, LlmError, LlmProvider, ToolCall,
};
use app::services::connectors::{
    ConnectorError, ConnectorHttpMethod, ConnectorHttpRequest, ConnectorTransport, FakeConnectorTransport,
    NoNetworkConnectorTransport, ReqwestConnectorTransport, is_allowed_redirect_host, oauth, validate_redirect_target,
};
use app::services::member_removal;
use laravel::crypt;
use laravel::db;
use laravel::model::{create, update};
use laravel::storage;
use laravel::testing::prelude::*;
use serde_json::json;

struct Fixture {
    firm_a: Firm,
    firm_b: Firm,
    admin_a: User,
    lawyer_a: User,
    no_perm_a: User,
    admin_b: User,
}

async fn user_by_email(email: &str) -> laravel::Result<User> {
    User::query()
        .filter(User::email.eq(email))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

async fn profile_by_name(name: &str) -> laravel::Result<Profile> {
    Profile::query()
        .filter(Profile::name.eq(name))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))
}

async fn setup_fixture(app: &Application) -> laravel::Result<Fixture> {
    app.seed(seeders::database).await;
    let admin_a = user_by_email("admin@gammarogoncalves.com.br").await?;
    let firm_a = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first()
        .await?
        .expect("demo firm");
    let lawyer_a = user_by_email("autonomo@gammarogoncalves.com.br").await?;
    let no_perm_a = user_by_email("colaborador@gammarogoncalves.com.br").await?;

    let autonomous = profile_by_name("AutonomousLawyer").await?;
    for key in [USE_CONNECTORS_PERMISSION, "law.vault.manage", "law.vault.view"] {
        if let Some(perm) = Permission::query().filter(Permission::key.eq(key)).first().await? {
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
    }

    let firm_b = create!(Firm::factory() {
        name: "Escritório B".to_string(),
        slug: "escritorio-b".to_string(),
    })
    .await?;
    let admin_b = create!(User::factory() {
        name: "Admin B".to_string(),
        email: "admin-b-conn@example.com".to_string(),
    })
    .await?;
    let admin_profile = profile_by_name("Administrator").await?;
    create!(FirmUser {
        firm_id: firm_b.id,
        user_id: admin_b.id,
        profile_id: admin_profile.id,
        active: true,
    })
    .await?;

    let _ = record_activity(Some(firm_a.id), Some(admin_a.id), "test.init", None, None, json!({})).await;

    Ok(Fixture {
        firm_a,
        firm_b,
        admin_a,
        lawyer_a,
        no_perm_a,
        admin_b,
    })
}

fn app_with_ms() -> Application {
    app::testing::configure()
        .with_env("MICROSOFT_CLIENT_ID", "ms-client-123")
        .with_env("MICROSOFT_CLIENT_SECRET", "ms-secret-456")
        .with_env("MICROSOFT_TENANT", "organizations")
        .create()
}

async fn enable_ms_for_firm(firm: &mut Firm, admin: &User) -> laravel::Result<()> {
    let mut id = firm.public_site_identity.clone().unwrap_or_default();
    id.microsoft_connector_enabled = true;
    id.microsoft_connector_confirmed_on = Some("2026-12-05".to_string());
    id.microsoft_connector_confirmed_by = Some(admin.id);
    id.microsoft_connector_revision += 1;
    update!(firm {
        public_site_identity: Some(id),
    })
    .await?;
    Ok(())
}

fn extract_query_param(url: &str, name: &str) -> Option<String> {
    let query = url.split_once('?')?.1;
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=')
            && k == name
        {
            return Some(v.to_string());
        }
    }
    None
}

#[derive(Default)]
struct ScriptedConnectorAgentLlm {
    step: Mutex<usize>,
}

impl LlmProvider for ScriptedConnectorAgentLlm {
    fn complete<'a>(&'a self, _req: &'a CompletionRequest) -> BoxFuture<'a, Result<AgentCompletion, LlmError>> {
        Box::pin(async move {
            let mut step = self.step.lock().expect("lock step");
            let current = *step;
            *step += 1;
            match current {
                0 => Ok(AgentCompletion {
                    content:
                        r#"{"subtasks":[{"agent_type":"documentos","objective":"Buscar contrato no Microsoft 365"}]}"#
                            .to_string(),
                    tool_calls: Vec::new(),
                    citations: Vec::new(),
                    usage: None,
                    provider: "fake".to_string(),
                    model: "fake".to_string(),
                    finish_reason: Some("stop".to_string()),
                    request_id: Some("r1".to_string()),
                    continuation: None,
                }),
                1 => Ok(AgentCompletion {
                    content: String::new(),
                    tool_calls: vec![ToolCall {
                        id: "tc1".to_string(),
                        name: "buscar_arquivos_externos".to_string(),
                        arguments: json!({ "query": "ContratoSigiloso" }),
                    }],
                    citations: Vec::new(),
                    usage: None,
                    provider: "fake".to_string(),
                    model: "fake".to_string(),
                    finish_reason: Some("tool_calls".to_string()),
                    request_id: Some("r2".to_string()),
                    continuation: None,
                }),
                2 => Ok(AgentCompletion {
                    content: "Encontrado metadado do arquivo externo.".to_string(),
                    tool_calls: Vec::new(),
                    citations: Vec::new(),
                    usage: None,
                    provider: "fake".to_string(),
                    model: "fake".to_string(),
                    finish_reason: Some("stop".to_string()),
                    request_id: Some("r3".to_string()),
                    continuation: None,
                }),
                _ => Ok(AgentCompletion {
                    content: "Resumo final sobre arquivos externos encontrados.".to_string(),
                    tool_calls: Vec::new(),
                    citations: Vec::new(),
                    usage: None,
                    provider: "fake".to_string(),
                    model: "fake".to_string(),
                    finish_reason: Some("stop".to_string()),
                    request_id: Some("r4".to_string()),
                    continuation: None,
                }),
            }
        })
    }

    fn embed<'a>(&'a self, _request: &'a EmbeddingRequest) -> BoxFuture<'a, Result<Embedding, LlmError>> {
        Box::pin(async { Err(LlmError::NotConfigured) })
    }
}

#[laravel::test(app = app_with_ms)]
async fn policy_and_firm_toggle_enforce_rbac_and_wipe_tokens_on_disable(app: Application) -> laravel::Result<()> {
    let mut fx = setup_fixture(&app).await?;

    // User without conectores.usar gets 403
    let res = app
        .get("/erp/juridico/arquivos-externos")
        .acting_as(&fx.no_perm_a)
        .await;
    res.assert_status(403);

    let res = app
        .post("/erp/juridico/arquivos-externos/conectar")
        .acting_as(&fx.no_perm_a)
        .await;
    res.assert_status(403);

    // Firm toggle off -> page renders "não configurado" and makes no network call
    let res = app.get("/erp/juridico/arquivos-externos").acting_as(&fx.lawyer_a).await;
    res.assert_status(200);
    assert!(res.text().contains("\"configured\":false"));
    assert_eq!(res.header("cache-control"), Some("private, no-store"));

    // Stale revision is rejected on firm toggle
    let res = app
        .post(format!("/adm/site-identity/{}/microsoft-connector", fx.firm_a.id))
        .form([("action", "enable"), ("microsoft_connector_revision", "99")])
        .acting_as(&fx.admin_a)
        .await;
    res.assert_redirect();

    // Admin enables Microsoft 365 with revision 0
    let res = app
        .post(format!("/adm/site-identity/{}/microsoft-connector", fx.firm_a.id))
        .form([("action", "enable"), ("microsoft_connector_revision", "0")])
        .acting_as(&fx.admin_a)
        .await;
    res.assert_redirect_to("/adm/site-identity");

    // Insert a connection in firm_a and another in firm_b
    let enc_access = crypt::encrypt_string("tok-a")?;
    let enc_refresh = crypt::encrypt_string("ref-a")?;
    let now_ts = laravel::now().timestamp() + std::time::Duration::from_secs(3600);
    db::query!(
        "INSERT INTO connector_connections (firm_id, user_id, provider, status, access_token_encrypted, refresh_token_encrypted, expires_at, scopes)
         VALUES ({fx.firm_a.id}, {fx.lawyer_a.id}, {PROVIDER_MICROSOFT_365}, {STATUS_CONNECTED}, {enc_access}, {enc_refresh}, {now_ts}, 'Files.Read.All')"
    )
    .statement()
    .await?;
    db::query!(
        "INSERT INTO connector_connections (firm_id, user_id, provider, status, access_token_encrypted, refresh_token_encrypted, expires_at, scopes)
         VALUES ({fx.firm_b.id}, {fx.admin_b.id}, {PROVIDER_MICROSOFT_365}, {STATUS_CONNECTED}, {enc_access}, {enc_refresh}, {now_ts}, 'Files.Read.All')"
    )
    .statement()
    .await?;

    // Disabling firm_a deletes firm_a's tokens in the same transaction, leaving firm_b untouched
    let res = app
        .post(format!("/adm/site-identity/{}/microsoft-connector", fx.firm_a.id))
        .form([("action", "disable"), ("microsoft_connector_revision", "1")])
        .acting_as(&fx.admin_a)
        .await;
    res.assert_redirect_to("/adm/site-identity");

    let count_a = ConnectorConnection::query()
        .filter(ConnectorConnection::firm_id.eq(fx.firm_a.id))
        .count()
        .await?;
    let count_b = ConnectorConnection::query()
        .filter(ConnectorConnection::firm_id.eq(fx.firm_b.id))
        .count()
        .await?;
    assert_eq!(count_a, 0);
    assert_eq!(count_b, 1);

    // Cross-firm toggle attempt returns 404
    let res = app
        .post(format!("/adm/site-identity/{}/microsoft-connector", fx.firm_b.id))
        .form([("action", "enable"), ("microsoft_connector_revision", "0")])
        .acting_as(&fx.admin_a)
        .await;
    res.assert_status(404);
    let _ = &mut fx;
    Ok(())
}

#[laravel::test(app = app_with_ms)]
async fn oauth_pkce_state_validation_refresh_and_reconnect(app: Application) -> laravel::Result<()> {
    let mut fx = setup_fixture(&app).await?;
    enable_ms_for_firm(&mut fx.firm_a, &fx.admin_a).await?;

    let fake = Arc::new(FakeConnectorTransport::new());
    app.swap_as(Arc::clone(&fake) as Arc<dyn ConnectorTransport>);

    // 1. Start OAuth flow
    let connect_res = app
        .post("/erp/juridico/arquivos-externos/conectar")
        .acting_as(&fx.lawyer_a)
        .await;
    let loc = connect_res.header("location").expect("redirect to Microsoft");
    assert!(loc.starts_with("https://login.microsoftonline.com/organizations/oauth2/v2.0/authorize"));
    assert!(loc.contains("code_challenge_method=S256"));
    assert!(loc.contains("Files.Read.All"));
    let state = extract_query_param(loc, "state").expect("state param");

    // 2. Bad state is rejected
    let res = app
        .get("/erp/juridico/arquivos-externos/callback?state=invalid-state&code=abc")
        .with_cookies_from(&connect_res)
        .acting_as(&fx.lawyer_a)
        .await;
    res.assert_status(400);

    // 3. Another user cannot consume lawyer_a's state
    let res = app
        .get(format!(
            "/erp/juridico/arquivos-externos/callback?state={state}&code=abc"
        ))
        .with_cookies_from(&connect_res)
        .acting_as(&fx.admin_a)
        .await;
    res.assert_status(400);

    // 3b. Different browser session (no cookies from connect_res) cannot consume lawyer_a's state
    let res = app
        .get(format!(
            "/erp/juridico/arquivos-externos/callback?state={state}&code=abc"
        ))
        .acting_as(&fx.lawyer_a)
        .await;
    res.assert_status(400);

    // 4. Valid callback exchanges code and stores encrypted tokens
    fake.push_json(
        ConnectorHttpMethod::Post,
        "https://login.microsoftonline.com/organizations/oauth2/v2.0/token",
        200,
        json!({
            "access_token": "secret-access-token-1",
            "refresh_token": "secret-refresh-token-1",
            "expires_in": 3600,
            "scope": "Files.Read.All Sites.Read.All offline_access User.Read"
        }),
    );
    fake.push_json(
        ConnectorHttpMethod::Get,
        "https://graph.microsoft.com/v1.0/me",
        200,
        json!({ "displayName": "Dra. Maria", "mail": "maria@escritorio.com.br" }),
    );

    let res = app
        .get(format!(
            "/erp/juridico/arquivos-externos/callback?state={state}&code=auth-code-1"
        ))
        .with_cookies_from(&connect_res)
        .acting_as(&fx.lawyer_a)
        .await;
    res.assert_redirect_to("/erp/juridico/arquivos-externos");

    // 5. Reusing the same state is rejected (single-use)
    let res = app
        .get(format!(
            "/erp/juridico/arquivos-externos/callback?state={state}&code=auth-code-1"
        ))
        .with_cookies_from(&connect_res)
        .acting_as(&fx.lawyer_a)
        .await;
    res.assert_status(400);

    // Verify tokens are encrypted at rest in DB
    let raw_tok: String = db::query!(
        "SELECT access_token_encrypted FROM connector_connections WHERE firm_id = {fx.firm_a.id} AND user_id = {fx.lawyer_a.id}"
    )
    .scalar()
    .await?
    .expect("connection row");
    assert!(!raw_tok.contains("secret-access-token-1"));

    // 6. Expired access token triggers refresh; invalid_grant marks connection reconnect_required
    let past = laravel::now().timestamp() - std::time::Duration::from_secs(120);
    db::query!(
        "UPDATE connector_connections SET expires_at = {past} WHERE firm_id = {fx.firm_a.id} AND user_id = {fx.lawyer_a.id}"
    )
    .update()
    .await?;

    fake.push_json(
        ConnectorHttpMethod::Post,
        "https://login.microsoftonline.com/organizations/oauth2/v2.0/token",
        400,
        json!({ "error": "invalid_grant", "error_description": "Token revoked" }),
    );

    let cfg = laravel::config();
    let ms_cfg = cfg.section::<MicrosoftConnector>();
    let err = oauth::get_valid_access_token(fake.as_ref(), ms_cfg, fx.firm_a.id, fx.lawyer_a.id)
        .await
        .expect_err("revoked refresh should fail");
    assert_eq!(err, app::services::connectors::ConnectorError::ReconnectRequired);

    let conn = ConnectorConnection::query()
        .filter(ConnectorConnection::firm_id.eq(fx.firm_a.id) & ConnectorConnection::user_id.eq(fx.lawyer_a.id))
        .first()
        .await?
        .expect("conn");
    assert_eq!(conn.status, STATUS_RECONNECT_REQUIRED);

    // 7. Disconnect deletes tokens and logs event
    let res = app
        .post("/erp/juridico/arquivos-externos/desconectar")
        .acting_as(&fx.lawyer_a)
        .await;
    res.assert_redirect_to("/erp/juridico/arquivos-externos");
    assert!(
        ConnectorConnection::query()
            .filter(ConnectorConnection::firm_id.eq(fx.firm_a.id) & ConnectorConnection::user_id.eq(fx.lawyer_a.id))
            .first()
            .await?
            .is_none()
    );

    let events: Vec<String> = ConnectorAuditLog::query()
        .filter(ConnectorAuditLog::firm_id.eq(fx.firm_a.id) & ConnectorAuditLog::user_id.eq(fx.lawyer_a.id))
        .order_by(ConnectorAuditLog::id.asc())
        .get()
        .await?
        .into_iter()
        .map(|l| l.event)
        .collect();
    assert_eq!(events, vec!["connect", "refresh_failed", "disconnect"]);

    // 8. Append-only trigger rejects UPDATE on connector_audit_logs
    let upd = db::query!("UPDATE connector_audit_logs SET event = 'tamper'")
        .update()
        .await;
    assert!(upd.is_err());

    Ok(())
}

#[laravel::test(app = app_with_ms)]
async fn import_is_idempotent_validates_mime_size_encryption_and_sealed_cases(app: Application) -> laravel::Result<()> {
    let mut fx = setup_fixture(&app).await?;
    enable_ms_for_firm(&mut fx.firm_a, &fx.admin_a).await?;

    let enc_access = crypt::encrypt_string("tok-import")?;
    let enc_refresh = crypt::encrypt_string("ref-import")?;
    let future = laravel::now().timestamp() + std::time::Duration::from_secs(3600);
    db::query!(
        "INSERT INTO connector_connections (firm_id, user_id, provider, status, access_token_encrypted, refresh_token_encrypted, expires_at, scopes)
         VALUES ({fx.firm_a.id}, {fx.lawyer_a.id}, {PROVIDER_MICROSOFT_365}, {STATUS_CONNECTED}, {enc_access}, {enc_refresh}, {future}, 'Files.Read.All')"
    )
    .statement()
    .await?;

    let fake = Arc::new(FakeConnectorTransport::new());
    app.swap_as(Arc::clone(&fake) as Arc<dyn ConnectorTransport>);

    let mut sealed_case = create!(LegalCase::factory() {
        firm_id: fx.firm_a.id,
        title: "Caso Sigiloso".to_string(),
        is_sealed: false,
    })
    .await?;
    let text = sealed_case.text();
    sealed_case.write_text(text, true).await?;

    let firm_b_case = create!(LegalCase::factory() {
        firm_id: fx.firm_b.id,
        title: "Caso B".to_string(),
        is_sealed: false,
    })
    .await?;

    // Cross-firm case returns 404
    let res = app
        .post("/erp/juridico/arquivos-externos/importar")
        .form([
            ("drive_id", "drv1"),
            ("item_id", "itm1"),
            ("title", "Peticao"),
            ("kind", "petition"),
            ("legal_case_id", &firm_b_case.id.to_string()),
        ])
        .acting_as(&fx.lawyer_a)
        .await;
    res.assert_status(404);

    // Sealed case where user is not a member returns 404
    let res = app
        .post("/erp/juridico/arquivos-externos/importar")
        .form([
            ("drive_id", "drv1"),
            ("item_id", "itm1"),
            ("title", "Peticao"),
            ("kind", "petition"),
            ("legal_case_id", &sealed_case.id.to_string()),
        ])
        .acting_as(&fx.lawyer_a)
        .await;
    res.assert_status(404);

    // Invalid MIME (plain text instead of PDF/JPEG/PNG) is rejected
    fake.push_json(
        ConnectorHttpMethod::Get,
        "https://graph.microsoft.com/v1.0/drives/drv1/items/badmime",
        200,
        json!({ "id": "badmime", "name": "notes.txt", "eTag": "etag-1", "size": 12 }),
    );
    fake.push_bytes(
        ConnectorHttpMethod::Get,
        "https://graph.microsoft.com/v1.0/drives/drv1/items/badmime/content",
        200,
        b"not a pdf!".to_vec(),
    );
    let res = app
        .post("/erp/juridico/arquivos-externos/importar")
        .form([
            ("drive_id", "drv1"),
            ("item_id", "badmime"),
            ("title", "Notas"),
            ("kind", "other"),
        ])
        .acting_as(&fx.lawyer_a)
        .await;
    res.assert_redirect();

    // Valid PDF import succeeds, encrypts on disk, and is idempotent by eTag
    let pdf_bytes = b"%PDF-1.4\n1 0 obj\n<<>>\nendobj\ntrailer\n<<>>\n%%EOF\n".to_vec();
    for _ in 0..2 {
        fake.push_json(
            ConnectorHttpMethod::Get,
            "https://graph.microsoft.com/v1.0/drives/drv1/items/pdf1",
            200,
            json!({ "id": "pdf1", "name": "ContratoExternoConfidencial.pdf", "eTag": "etag-pdf-1", "size": pdf_bytes.len() }),
        );
        fake.push_bytes(
            ConnectorHttpMethod::Get,
            "https://graph.microsoft.com/v1.0/drives/drv1/items/pdf1/content",
            200,
            pdf_bytes.clone(),
        );
        let res = app
            .post("/erp/juridico/arquivos-externos/importar")
            .form([
                ("drive_id", "drv1"),
                ("item_id", "pdf1"),
                ("title", "Contrato Importado"),
                ("kind", "contract"),
            ])
            .acting_as(&fx.lawyer_a)
            .await;
        res.assert_redirect_to("/erp/juridico/arquivos-externos");
    }

    let docs = VaultDocument::query()
        .filter(VaultDocument::firm_id.eq(fx.firm_a.id) & VaultDocument::external_item_id.eq(Some("pdf1".to_string())))
        .get()
        .await?;
    assert_eq!(docs.len(), 1);
    let doc = &docs[0];
    assert_eq!(doc.external_connector.as_deref(), Some(PROVIDER_MICROSOFT_365));
    assert_eq!(doc.external_etag.as_deref(), Some("etag-pdf-1"));
    assert!(!doc.title_encrypted.contains("Contrato"));

    let disk_bytes = storage::disk(&doc.disk)?.get(&doc.storage_path).await?;
    assert_ne!(disk_bytes.as_ref(), pdf_bytes.as_slice());

    Ok(())
}

#[laravel::test(app = app_with_ms)]
async fn agent_tool_searches_metadata_only_and_never_hits_network_without_fake(
    app: Application,
) -> laravel::Result<()> {
    let mut fx = setup_fixture(&app).await?;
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

const ROTATION_OLD_KEY: &str = "test-only-old-key-for-connector!";
const ROTATION_NEW_KEY: &str = "test-only-new-key-for-connector!";

fn app_with_previous_key() -> Application {
    app::testing::configure()
        .with_env("APP_CIPHER", "AES-256-CBC")
        .with_env("APP_KEY", ROTATION_NEW_KEY)
        .with_env("APP_PREVIOUS_KEYS", ROTATION_OLD_KEY)
        .create()
}

#[laravel::test(app = app_with_previous_key)]
async fn sealed_rotate_keys_rewrites_connector_tokens_and_states(app: Application) -> laravel::Result<()> {
    let fx = setup_fixture(&app).await?;
    let old_enc = crypt::Encrypter::new(ROTATION_OLD_KEY.as_bytes(), crypt::Cipher::Aes256Cbc)?;
    let old_access = old_enc.encrypt_string("tok-rotate")?;
    let old_refresh = old_enc.encrypt_string("ref-rotate")?;
    let old_verifier = old_enc.encrypt_string("ver-rotate")?;
    let future = laravel::now().timestamp() + std::time::Duration::from_secs(3600);
    let state_hash = oauth::hash_token("state-rotate");
    let sess_hash = oauth::hash_token("sess-rotate");

    db::query!(
        "INSERT INTO connector_connections (firm_id, user_id, provider, status, access_token_encrypted, refresh_token_encrypted, expires_at, scopes)
         VALUES ({fx.firm_a.id}, {fx.lawyer_a.id}, {PROVIDER_MICROSOFT_365}, {STATUS_CONNECTED}, {old_access}, {old_refresh}, {future}, 'Files.Read.All')"
    )
    .statement()
    .await?;
    db::query!(
        "INSERT INTO connector_oauth_states (firm_id, user_id, provider, session_id_hash, state_hash, code_verifier_encrypted, expires_at)
         VALUES ({fx.firm_a.id}, {fx.lawyer_a.id}, {PROVIDER_MICROSOFT_365}, {sess_hash}, {state_hash}, {old_verifier}, {future})"
    )
    .statement()
    .await?;

    app.command("sealed:rotate-keys").await.assert_successful();

    let new_enc = crypt::Encrypter::new(ROTATION_NEW_KEY.as_bytes(), crypt::Cipher::Aes256Cbc)?;
    let raw_access: String = db::query!(
        "SELECT access_token_encrypted FROM connector_connections WHERE firm_id = {fx.firm_a.id} AND user_id = {fx.lawyer_a.id}"
    )
    .scalar()
    .await?
    .expect("raw access");
    let raw_state: String =
        db::query!("SELECT code_verifier_encrypted FROM connector_oauth_states WHERE firm_id = {fx.firm_a.id}")
            .scalar()
            .await?
            .expect("raw state");
    assert_eq!(new_enc.decrypt_string(&raw_access)?, "tok-rotate");
    assert_eq!(new_enc.decrypt_string(&raw_state)?, "ver-rotate");

    Ok(())
}

#[laravel::test(app = app_with_ms)]
async fn browse_401_forces_refresh_and_persists_reconnect_required(app: Application) -> laravel::Result<()> {
    let mut fx = setup_fixture(&app).await?;
    enable_ms_for_firm(&mut fx.firm_a, &fx.admin_a).await?;

    let enc_access = crypt::encrypt_string("tok-stale")?;
    let enc_refresh = crypt::encrypt_string("ref-revoked")?;
    let future = laravel::now().timestamp() + std::time::Duration::from_secs(3600);
    db::query!(
        "INSERT INTO connector_connections (firm_id, user_id, provider, status, access_token_encrypted, refresh_token_encrypted, expires_at, scopes)
         VALUES ({fx.firm_a.id}, {fx.lawyer_a.id}, {PROVIDER_MICROSOFT_365}, {STATUS_CONNECTED}, {enc_access}, {enc_refresh}, {future}, 'Files.Read.All')"
    )
    .statement()
    .await?;

    let fake = Arc::new(FakeConnectorTransport::new());
    app.swap_as(Arc::clone(&fake) as Arc<dyn ConnectorTransport>);

    // Graph returns 401 on browse -> triggers forced refresh -> invalid_grant persists reconnect_required + refresh_failed
    fake.push_json(
        ConnectorHttpMethod::Get,
        "https://graph.microsoft.com/v1.0/me/drives",
        401,
        json!({ "error": { "code": "InvalidAuthenticationToken" } }),
    );
    fake.push_json(
        ConnectorHttpMethod::Post,
        "https://login.microsoftonline.com/organizations/oauth2/v2.0/token",
        400,
        json!({ "error": "invalid_grant" }),
    );

    let res = app.get("/erp/juridico/arquivos-externos").acting_as(&fx.lawyer_a).await;
    res.assert_status(200);
    assert!(res.text().contains("\"connection_status\":\"reconnect_required\""));

    let conn = ConnectorConnection::query()
        .filter(ConnectorConnection::firm_id.eq(fx.firm_a.id) & ConnectorConnection::user_id.eq(fx.lawyer_a.id))
        .first()
        .await?
        .expect("conn");
    assert_eq!(conn.status, STATUS_RECONNECT_REQUIRED);

    let failed_logs = ConnectorAuditLog::query()
        .filter(
            ConnectorAuditLog::firm_id.eq(fx.firm_a.id)
                & ConnectorAuditLog::user_id.eq(fx.lawyer_a.id)
                & ConnectorAuditLog::event.eq("refresh_failed"),
        )
        .count()
        .await?;
    assert_eq!(failed_logs, 1);

    Ok(())
}

#[test]
fn redirect_policy_enforces_https_allowlist_hops_and_blocks_private_hosts() {
    // Allowlisted Microsoft hosts pass and detect cross-origin for Authorization stripping
    let (url, same) = validate_redirect_target(
        "https://graph.microsoft.com/v1.0/drives/d1/items/i1/content",
        "https://public.bn.files.1drv.com/y4m_preauth",
        0,
    )
    .expect("1drv.com should be allowed");
    assert_eq!(url, "https://public.bn.files.1drv.com/y4m_preauth");
    assert!(!same);

    for host in [
        "tenant.sharepoint.com",
        "cdn.onedrive.com",
        "files.microsoftpersonalcontent.com",
        "dl.office.net",
        "eastus.svc.ms",
        "graph.microsoft.com",
    ] {
        assert!(is_allowed_redirect_host(host), "expected {host} to be allowed");
    }

    // Same-origin redirect keeps same=true
    let (_, same_origin) = validate_redirect_target(
        "https://graph.microsoft.com/v1.0/a",
        "https://graph.microsoft.com/v1.0/b",
        1,
    )
    .expect("same origin allowed");
    assert!(same_origin);

    // Max 3 hops enforced (hop 0, 1, 2 allowed; hop 3 rejected)
    assert!(matches!(
        validate_redirect_target("https://graph.microsoft.com/a", "https://tenant.sharepoint.com/b", 3),
        Err(ConnectorError::Transport(_))
    ));

    // HTTP downgrade rejected
    assert!(validate_redirect_target("https://graph.microsoft.com/a", "http://tenant.sharepoint.com/b", 0).is_err());

    // IP literals, loopback, link-local, private/internal, and unallowlisted hosts rejected
    for bad in [
        "https://127.0.0.1/secret",
        "https://169.254.169.254/latest/meta-data",
        "https://10.0.0.1/admin",
        "https://[::1]/secret",
        "https://localhost/secret",
        "https://evil.localhost/secret",
        "https://internal.local/secret",
        "https://metadata.internal/secret",
        "https://intranet/secret",
        "https://sharepoint.com/bare",
        "https://evil.example.com/steal",
    ] {
        assert!(
            validate_redirect_target("https://graph.microsoft.com/v1.0/item", bad, 0).is_err(),
            "expected {bad} to be rejected"
        );
    }
}

#[tokio::test]
async fn reqwest_transport_streams_chunks_and_aborts_before_reading_full_body() {
    use tokio::io::AsyncWriteExt;
    use tokio::net::TcpListener;

    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind loopback");
    let addr = listener.local_addr().expect("local addr");

    let (done_tx, done_rx) = tokio::sync::oneshot::channel::<()>();
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.expect("accept");
        // Chunked response with no Content-Length; first two chunks total 1024 bytes, exceeding limit 512.
        // Server then waits on done_rx without sending the terminating chunk, proving client aborts early.
        let header = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n";
        socket.write_all(header.as_bytes()).await.expect("write header");
        let chunk = format!("200\r\n{}\r\n", "a".repeat(512));
        socket.write_all(chunk.as_bytes()).await.expect("write chunk 1");
        let _ = socket.write_all(chunk.as_bytes()).await;
        let _ = done_rx.await;
    });

    let transport = ReqwestConnectorTransport;
    let res = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        transport.send(ConnectorHttpRequest {
            method: ConnectorHttpMethod::Get,
            url: format!("http://{addr}/stream"),
            headers: Vec::new(),
            form_body: None,
            max_response_bytes: 512,
        }),
    )
    .await
    .expect("must abort without waiting for EOF");

    assert_eq!(res.expect_err("must reject oversized stream"), ConnectorError::TooLarge);
    let _ = done_tx.send(());
    let _ = server.await;
}

#[laravel::test(app = app_with_ms)]
async fn import_external_file_proposal_approval_idempotency_policies_cross_firm_and_auto_run(
    app: Application,
) -> laravel::Result<()> {
    Box::pin(async move {
        let mut fx = setup_fixture(&app).await?;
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

#[laravel::test(app = app_with_ms)]
async fn two_concurrent_approvals_with_null_etag_produce_one_document(app: Application) -> laravel::Result<()> {
    Box::pin(async move {
        let mut fx = setup_fixture(&app).await?;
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
        let mut fx = setup_fixture(&app).await?;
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

#[laravel::test]
async fn external_import_dedupe_is_scoped_by_case_and_contact_and_never_leaks_sealed_cases(
    app: Application,
) -> laravel::Result<()> {
    let fx = setup_fixture(&app).await?;
    let _disk = storage::fake(app::config::filesystems::VAULT_DISK)?;

    let mut sealed_case = create!(LegalCase::factory() { firm_id: fx.firm_a.id }).await?;
    sealed_case.seal(fx.admin_a.id).await?;
    let open_case = create!(LegalCase::factory() { firm_id: fx.firm_a.id }).await?;
    let contact = create!(app::models::Contact::factory() { firm_id: fx.firm_a.id }).await?;
    let pdf = b"%PDF-1.4\n1 0 obj\n<<>>\nendobj\ntrailer\n<<>>\n%%EOF\n".to_vec();

    let source = || app::services::vault::ExternalSource {
        connector: "microsoft_365",
        drive_id: "drv1",
        item_id: "shared-item",
        etag: Some("etag-shared"),
    };

    // 1. Import into sealed case A.
    let (doc_sealed, created_sealed) = app::services::vault::import_external_bytes(
        fx.firm_a.id,
        app::services::vault::NewDocument {
            title: "Arquivo sigiloso",
            kind: "contract",
            legal_case_id: Some(sealed_case.id),
            contact_id: None,
            uploaded_by_id: Some(fx.admin_a.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        source(),
        pdf.clone(),
    )
    .await?;
    assert!(created_sealed);
    assert_eq!(doc_sealed.legal_case_id, Some(sealed_case.id));

    // 2. Importing the same external file into case B must create a distinct document,
    // never returning the sealed case's document.
    let (doc_open, created_open) = app::services::vault::import_external_bytes(
        fx.firm_a.id,
        app::services::vault::NewDocument {
            title: "Arquivo aberto",
            kind: "contract",
            legal_case_id: Some(open_case.id),
            contact_id: None,
            uploaded_by_id: Some(fx.lawyer_a.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        source(),
        pdf.clone(),
    )
    .await?;
    assert!(created_open);
    assert_ne!(doc_open.id, doc_sealed.id);
    assert_eq!(doc_open.legal_case_id, Some(open_case.id));

    // 3. Re-importing into the same case B is idempotent.
    let (doc_open_again, created_open_again) = app::services::vault::import_external_bytes(
        fx.firm_a.id,
        app::services::vault::NewDocument {
            title: "Arquivo aberto",
            kind: "contract",
            legal_case_id: Some(open_case.id),
            contact_id: None,
            uploaded_by_id: Some(fx.lawyer_a.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        source(),
        pdf.clone(),
    )
    .await?;
    assert!(!created_open_again);
    assert_eq!(doc_open_again.id, doc_open.id);

    // 4. Importing with a contact_id (no case) also creates its own copy and dedupes within that scope.
    let (doc_contact, created_contact) = app::services::vault::import_external_bytes(
        fx.firm_a.id,
        app::services::vault::NewDocument {
            title: "Arquivo do contato",
            kind: "contract",
            legal_case_id: None,
            contact_id: Some(contact.id),
            uploaded_by_id: Some(fx.lawyer_a.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        source(),
        pdf.clone(),
    )
    .await?;
    assert!(created_contact);
    assert_ne!(doc_contact.id, doc_sealed.id);
    assert_ne!(doc_contact.id, doc_open.id);

    let (doc_contact_again, created_contact_again) = app::services::vault::import_external_bytes(
        fx.firm_a.id,
        app::services::vault::NewDocument {
            title: "Arquivo do contato",
            kind: "contract",
            legal_case_id: None,
            contact_id: Some(contact.id),
            uploaded_by_id: Some(fx.lawyer_a.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        source(),
        pdf,
    )
    .await?;
    assert!(!created_contact_again);
    assert_eq!(doc_contact_again.id, doc_contact.id);

    Ok(())
}

#[laravel::test(app = app_with_ms)]
async fn graph_path_segment_validation_rejects_traversal_and_unsafe_ids_with_422(
    app: Application,
) -> laravel::Result<()> {
    let mut fx = setup_fixture(&app).await?;
    enable_ms_for_firm(&mut fx.firm_a, &fx.admin_a).await?;

    let enc_access = crypt::encrypt_string("tok-b7")?;
    let enc_refresh = crypt::encrypt_string("ref-b7")?;
    let future = laravel::now().timestamp() + std::time::Duration::from_secs(3600);
    db::query!(
        "INSERT INTO connector_connections (firm_id, user_id, provider, status, access_token_encrypted, refresh_token_encrypted, expires_at, scopes)
         VALUES ({fx.firm_a.id}, {fx.lawyer_a.id}, {PROVIDER_MICROSOFT_365}, {STATUS_CONNECTED}, {enc_access}, {enc_refresh}, {future}, 'Files.Read.All')"
    )
    .statement()
    .await?;

    let fake = Arc::new(FakeConnectorTransport::new());
    app.swap_as(Arc::clone(&fake) as Arc<dyn ConnectorTransport>);

    use app::services::connectors::DocumentConnector as _;
    let connector = app::services::connectors::microsoft::MicrosoftGraphConnector::new(
        Arc::clone(&fake) as Arc<dyn ConnectorTransport>
    );
    for bad_id in ["..", "../secret", "a/b", "a.b", "a?x=1", "a%2e%2e", ""] {
        assert!(connector.get_item("tok", bad_id, "itm1").await.is_err());
        assert!(connector.get_item("tok", "drv1", bad_id).await.is_err());
        assert!(connector.download_bytes("tok", bad_id, "itm1", 1024).await.is_err());
        assert!(connector.list_items("tok", Some(bad_id), None, None).await.is_err());
        assert!(
            connector
                .list_items("tok", Some("drv1"), Some(bad_id), None)
                .await
                .is_err()
        );
    }

    // Valid SharePoint/OneDrive IDs pass validation and hit the transport.
    assert!(connector.get_item("tok", "b!abc_123-XYZ", "01BYE5!123").await.is_err()); // Fake transport empty -> Transport error, not ID error

    // HTTP import endpoint rejects traversal IDs with 422.
    app.post("/erp/juridico/arquivos-externos/importar")
        .acting_as(&fx.lawyer_a)
        .header("accept", "application/json")
        .form([
            ("drive_id", "drv1"),
            ("item_id", "../me/drive/root"),
            ("title", "Teste"),
            ("kind", "contract"),
        ])
        .await
        .assert_status(422);

    Ok(())
}

#[laravel::test]
async fn daily_retention_sweeps_expired_and_used_connector_oauth_states(app: Application) -> laravel::Result<()> {
    let fx = setup_fixture(&app).await?;
    let now_ts = laravel::now().timestamp();
    let enc_verifier = crypt::encrypt_string("pkce-verifier")?;
    let expired_at = now_ts - std::time::Duration::from_secs(60);
    let active_until = now_ts + std::time::Duration::from_secs(600);
    let used_at = now_ts - std::time::Duration::from_secs(10);

    for (state_hash, expires_at, used) in [
        ("state-expired", expired_at, None),
        ("state-used", active_until, Some(used_at)),
        ("state-active", active_until, None),
    ] {
        db::query!(
            "INSERT INTO connector_oauth_states
             (firm_id, user_id, provider, session_id_hash, state_hash, code_verifier_encrypted, expires_at, used_at)
             VALUES ({fx.firm_a.id}, {fx.lawyer_a.id}, {PROVIDER_MICROSOFT_365}, 'sess-hash', {state_hash}, {enc_verifier}, {expires_at}, {used})"
        )
        .statement()
        .await?;
    }

    app::jobs::ApplyRetention.handle().await?;

    let remaining: Vec<String> =
        db::query!("SELECT state_hash FROM connector_oauth_states WHERE firm_id = {fx.firm_a.id}")
            .select_as::<String>()
            .await?
            .into_iter()
            .map(|s| s.trim_end().to_string())
            .collect();
    assert_eq!(remaining, vec!["state-active".to_string()]);

    Ok(())
}
