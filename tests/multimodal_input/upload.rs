use super::{
    HEIC, JPEG, M4A, MP3, OGG, PDF, PNG, RecordingProvider, WAV, WEBM, WEBP, app_with_ai_enabled,
    app_with_ai_enabled_queued, setup_firm_and_admin, staged_uploads,
};
use app::config::filesystems::VAULT_DISK;
use app::models::{
    AgentMessageRecord, AgentRun, AgentRunAttachment, AgentSession, Firm, FirmUser, LegalCase, Profile, User,
    VaultAccessLog, VaultDocument,
};
use app::services::agent_runtime::{RuntimeBudgets, execute_run_with_budgets};
use app::services::vault::{self, NewDocument};
use laravel::http::client::Attachment;
use laravel::model::create;
use laravel::stream::TryStreamExt;
use laravel::testing::prelude::*;
use laravel::{db, storage};

#[laravel::test(app = app_with_ai_enabled)]
async fn upload_validation_rejects_spoofed_oversized_and_excess_attachments(app: Application) -> laravel::Result<()> {
    let (_firm, admin) = setup_firm_and_admin().await?;
    let _disk = storage::fake(VAULT_DISK)?;
    let before_temp = staged_uploads();

    // 1. Spoofed PDF rejected by magic-byte sniffing.
    app.post("/erp/juridico/agentes")
        .acting_as(&admin)
        .header("accept", "application/json")
        .form([("prompt", "Analise este arquivo")])
        .attach(
            "attachments",
            Attachment::from_data(b"not a real pdf".to_vec(), "fake.pdf"),
        )
        .await
        .assert_status(422);

    // 2. Oversized single file (> 10 MiB) rejected.
    let mut too_big = PDF.to_vec();
    too_big.resize(10 * 1024 * 1024 + 1, b' ');
    app.post("/erp/juridico/agentes")
        .acting_as(&admin)
        .header("accept", "application/json")
        .form([("prompt", "Analise este arquivo grande")])
        .attach("attachments", Attachment::from_data(too_big, "grande.pdf"))
        .await
        .assert_status(422);

    // 3. More than 5 files rejected.
    app.post("/erp/juridico/agentes")
        .acting_as(&admin)
        .header("accept", "application/json")
        .form([("prompt", "Analise seis arquivos")])
        .attach("attachments", Attachment::from_data(PDF.to_vec(), "1.pdf"))
        .attach("attachments", Attachment::from_data(JPEG.to_vec(), "2.jpg"))
        .attach("attachments", Attachment::from_data(PNG.to_vec(), "3.png"))
        .attach("attachments", Attachment::from_data(WEBP.to_vec(), "4.webp"))
        .attach("attachments", Attachment::from_data(MP3.to_vec(), "5.mp3"))
        .attach("attachments", Attachment::from_data(WAV.to_vec(), "6.wav"))
        .await
        .assert_status(422);

    // 4. Total raw size > 15 MiB rejected (two 8 MiB files).
    let mut eight_mb = PDF.to_vec();
    eight_mb.resize(8 * 1024 * 1024, b' ');
    app.post("/erp/juridico/agentes")
        .acting_as(&admin)
        .header("accept", "application/json")
        .form([("prompt", "Analise dois arquivos de 8 MB")])
        .attach("attachments", Attachment::from_data(eight_mb.clone(), "a.pdf"))
        .attach("attachments", Attachment::from_data(eight_mb, "b.pdf"))
        .await
        .assert_status(422);

    assert_eq!(staged_uploads(), before_temp);
    Ok(())
}

#[laravel::test(app = app_with_ai_enabled_queued)]
async fn upload_accepts_all_supported_multimodal_formats_and_logs_to_vault(app: Application) -> laravel::Result<()> {
    let (_firm, admin) = setup_firm_and_admin().await?;
    let _disk = storage::fake(VAULT_DISK)?;
    let before_temp = staged_uploads();

    // All supported multimodal formats succeed and store encrypted in Vault with upload log.
    for (bytes, filename, expected_mime) in [
        (PDF, "doc.pdf", "application/pdf"),
        (JPEG, "foto.jpg", "image/jpeg"),
        (PNG, "img.png", "image/png"),
        (WEBP, "img.webp", "image/webp"),
        (HEIC, "foto.heic", "image/heic"),
        (MP3, "audio.mp3", "audio/mpeg"),
        (WAV, "audio.wav", "audio/wav"),
        (M4A, "audio.m4a", "audio/m4a"),
        (OGG, "audio.ogg", "audio/ogg"),
        (WEBM, "gravacao.webm", "video/webm"),
    ] {
        app.post("/erp/juridico/agentes")
            .acting_as(&admin)
            .form([("prompt", "Analise o anexo enviado")])
            .attach("attachments", Attachment::from_data(bytes.to_vec(), filename))
            .await
            .assert_status(302);

        let att = AgentRunAttachment::query()
            .order_by(AgentRunAttachment::id.desc())
            .first_or_fail()
            .await?;
        assert_eq!(att.mime_type, expected_mime);

        let doc = VaultDocument::find_or_fail(att.vault_document_id).await?;
        assert_eq!(doc.mime_type, expected_mime);
        let stored_title = vault::title(&doc)?;
        assert_eq!(stored_title, "Anexo do Assistente");
        assert!(!stored_title.contains(filename));
        assert_eq!(vault::contents(&doc).await?, bytes);

        let log = VaultAccessLog::query()
            .filter(VaultAccessLog::document_id.eq(doc.id) & VaultAccessLog::action.eq("upload"))
            .first()
            .await?;
        assert!(log.is_some());
    }

    assert_eq!(staged_uploads(), before_temp);
    Ok(())
}

#[laravel::test]
async fn cross_firm_and_other_user_session_returns_404_with_attachments(app: Application) -> laravel::Result<()> {
    let (firm_a, admin_a) = setup_firm_and_admin().await?;
    let _disk = storage::fake(VAULT_DISK)?;

    let session = create!(AgentSession {
        firm_id: firm_a.id,
        user_id: admin_a.id,
        legal_case_id: None,
        title_encrypted: "Sessão privada".to_string(),
    })
    .await?;

    let firm_b = create!(Firm::factory() {
        name: "Outro Escritório",
        slug: "outro-escritorio-mm",
    })
    .await?;
    let admin_b = create!(User::factory() {
        name: "Admin B",
        email: "admin-b-mm@outro.com.br",
    })
    .await?;
    let profile = Profile::query()
        .filter(Profile::name.eq("Administrator"))
        .first_or_fail()
        .await?;
    create!(FirmUser {
        firm_id: firm_b.id,
        user_id: admin_b.id,
        profile_id: profile.id,
        active: true,
    })
    .await?;

    app.post(format!("/erp/juridico/agentes/{}/runs", session.id))
        .acting_as(&admin_b)
        .form([("prompt", "Tentativa cross-firm")])
        .attach("attachments", Attachment::from_data(PDF.to_vec(), "doc.pdf"))
        .await
        .assert_status(404);

    Ok(())
}

#[laravel::test(app = app_with_ai_enabled)]
async fn sealed_case_attachments_are_never_sent_to_provider(app: Application) -> laravel::Result<()> {
    let (firm, admin) = setup_firm_and_admin().await?;
    let _disk = storage::fake(VAULT_DISK)?;

    let mut sealed_case = create!(LegalCase::factory() { firm_id: firm.id }).await?;
    let mut text = sealed_case.text();
    text.title = "Caso Sigiloso Multimodal".to_string();
    sealed_case.write_text(text, true).await?;

    // Upload to a sealed case is rejected with 422.
    app.post("/erp/juridico/agentes")
        .acting_as(&admin)
        .header("accept", "application/json")
        .form([
            ("prompt", "Analise o anexo deste processo"),
            ("legal_case_id", &sealed_case.id.to_string()),
        ])
        .attach("attachments", Attachment::from_data(PDF.to_vec(), "sigiloso.pdf"))
        .await
        .assert_status(422);

    // Defense-in-depth: attach to an open case, then seal it before execution.
    let mut open_case = create!(LegalCase::factory() { firm_id: firm.id }).await?;
    let mut open_text = open_case.text();
    open_text.title = "Caso que será selado".to_string();
    open_case.write_text(open_text, false).await?;

    let doc = vault::store_attachment_bytes(
        firm.id,
        NewDocument {
            title: "Anexo sensível",
            kind: "other",
            legal_case_id: Some(open_case.id),
            contact_id: None,
            uploaded_by_id: Some(admin.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        PDF.to_vec(),
        Some("application/pdf"),
    )
    .await?;

    let session = create!(AgentSession {
        firm_id: firm.id,
        user_id: admin.id,
        legal_case_id: None,
        title_encrypted: "Sessão antes do sigilo".to_string(),
    })
    .await?;
    let run = create!(AgentRun {
        firm_id: firm.id,
        session_id: session.id,
        user_id: admin.id,
        legal_case_id: None,
        status: "queued".to_string(),
        prompt_encrypted: "Leia o documento".to_string(),
        token_budget: 10_000,
        tokens_used: 0,
    })
    .await?;
    create!(AgentRunAttachment {
        firm_id: firm.id,
        session_id: session.id,
        run_id: run.id,
        vault_document_id: doc.id,
        mime_type: doc.mime_type.clone(),
        size_bytes: doc.size_bytes,
    })
    .await?;

    // Seal the case before the background job runs.
    let text_before_seal = open_case.text();
    open_case.write_text(text_before_seal, true).await?;

    let provider = RecordingProvider::default();
    let finished = execute_run_with_budgets(&provider, &admin, run, RuntimeBudgets::default()).await?;

    assert_eq!(finished.status, "failed");
    assert_eq!(finished.error_code.as_deref(), Some("sealed_attachment_blocked"));
    assert!(
        provider.captured().is_empty(),
        "sealed case attachment must never trigger any provider request"
    );

    // Approved-plan runs with attachments must also fail closed when the attachment's case is sealed.
    let approved_run = create!(AgentRun {
        firm_id: firm.id,
        session_id: session.id,
        user_id: admin.id,
        legal_case_id: None,
        status: "queued".to_string(),
        prompt_encrypted: "Analise após aprovação do plano".to_string(),
        plan_json_encrypted: Some(r#"[{"agent_type":"pesquisador","objective":"Ler documento anexado"}]"#.to_string(),),
        plan_revision: 1,
        plan_approved_by_id: Some(admin.id),
        plan_approved_at: Some(laravel::now().timestamp()),
        token_budget: 10_000,
        tokens_used: 0,
    })
    .await?;
    create!(AgentRunAttachment {
        firm_id: firm.id,
        session_id: session.id,
        run_id: approved_run.id,
        vault_document_id: doc.id,
        mime_type: doc.mime_type.clone(),
        size_bytes: doc.size_bytes,
    })
    .await?;

    let approved_finished =
        execute_run_with_budgets(&provider, &admin, approved_run, RuntimeBudgets::default()).await?;
    assert_eq!(approved_finished.status, "failed");
    assert_eq!(
        approved_finished.error_code.as_deref(),
        Some("sealed_attachment_blocked")
    );
    assert!(
        provider.captured().is_empty(),
        "approved plan run with sealed attachment must never trigger any provider request"
    );

    Ok(())
}

#[laravel::test(app = app_with_ai_enabled_queued)]
async fn json_prompt_with_empty_attachments_array_succeeds_and_non_empty_is_rejected(
    app: Application,
) -> laravel::Result<()> {
    let (_firm, admin) = setup_firm_and_admin().await?;
    let _disk = storage::fake(VAULT_DISK)?;

    // 1. Create-session route accepts JSON with `"attachments": []` (Inertia form default when no files selected).
    app.post("/erp/juridico/agentes")
        .acting_as(&admin)
        .json(serde_json::json!({
            "prompt": "Analise sem anexos",
            "routing_mode": "automatico",
            "attachments": [],
        }))
        .await
        .assert_status(302);

    let session = AgentSession::query()
        .order_by(AgentSession::id.desc())
        .first_or_fail()
        .await?;

    // 2. Post-message route also accepts JSON with `"attachments": []`.
    app.post(format!("/erp/juridico/agentes/{}/runs", session.id))
        .acting_as(&admin)
        .json(serde_json::json!({
            "prompt": "Continuar sem anexos",
            "routing_mode": "automatico",
            "attachments": [],
        }))
        .await
        .assert_status(302);

    // 3. Non-empty array for `attachments` in JSON is still rejected with 400.
    app.post("/erp/juridico/agentes")
        .acting_as(&admin)
        .json(serde_json::json!({
            "prompt": "Anexo inválido em JSON",
            "attachments": ["not-a-file"],
        }))
        .await
        .assert_status(400);

    // 4. Empty array on a non-file field is still rejected with 400.
    app.post("/erp/juridico/agentes")
        .acting_as(&admin)
        .json(serde_json::json!({
            "prompt": "Campo escalar com array",
            "routing_mode": [],
        }))
        .await
        .assert_status(400);

    Ok(())
}

#[laravel::test(app = app_with_ai_enabled_queued)]
async fn agent_run_creation_is_atomic_on_invalid_second_file_and_forced_tx_failure(
    app: Application,
) -> laravel::Result<()> {
    let (_firm, admin) = setup_firm_and_admin().await?;
    let disk = storage::fake(VAULT_DISK)?;

    // 1. Invalid second file must fail validation before creating any DB row or Vault object.
    app.post("/erp/juridico/agentes")
        .acting_as(&admin)
        .header("accept", "application/json")
        .form([("prompt", "Dois anexos, segundo inválido")])
        .attach("attachments", Attachment::from_data(PDF.to_vec(), "1.pdf"))
        .attach("attachments", Attachment::from_data(b"not a pdf".to_vec(), "2.pdf"))
        .await
        .assert_status(422);

    assert_eq!(AgentSession::query().count().await?, 0);
    assert_eq!(AgentRun::query().count().await?, 0);
    assert_eq!(VaultDocument::query().count().await?, 0);
    assert_eq!(AgentRunAttachment::query().count().await?, 0);
    assert_eq!(AgentMessageRecord::query().count().await?, 0);
    assert!(disk.all_files("firms").try_next().await?.is_none());

    // 2. Forced mid-transaction failure after VaultDocument + AgentRunAttachment inserts
    // must roll back every row AND delete the written Vault object.
    db::query!(
        "CREATE OR REPLACE FUNCTION test_fail_agent_message_insert() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN RAISE EXCEPTION 'forced mid-tx failure'; END;
         $$"
    )
    .statement()
    .await?;
    db::query!(
        "CREATE TRIGGER test_fail_agent_message_insert_trg
         BEFORE INSERT ON agent_messages
         FOR EACH ROW EXECUTE FUNCTION test_fail_agent_message_insert()"
    )
    .statement()
    .await?;

    let response = app
        .post("/erp/juridico/agentes")
        .acting_as(&admin)
        .form([("prompt", "Falha forçada na transação")])
        .attach("attachments", Attachment::from_data(PDF.to_vec(), "1.pdf"))
        .await;
    assert!(response.status().is_server_error());

    db::query!("DROP TRIGGER IF EXISTS test_fail_agent_message_insert_trg ON agent_messages")
        .statement()
        .await?;
    db::query!("DROP FUNCTION IF EXISTS test_fail_agent_message_insert()")
        .statement()
        .await?;

    assert_eq!(AgentSession::query().count().await?, 0);
    assert_eq!(AgentRun::query().count().await?, 0);
    assert_eq!(VaultDocument::query().count().await?, 0);
    assert_eq!(AgentRunAttachment::query().count().await?, 0);
    assert_eq!(AgentMessageRecord::query().count().await?, 0);
    assert!(disk.all_files("firms").try_next().await?.is_none());

    Ok(())
}
