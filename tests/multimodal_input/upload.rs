use super::{
    HEIC, JPEG, M4A, MP3, OGG, PDF, PNG, RecordingProvider, WAV, WEBM, WEBP, app_with_ai_enabled_queued,
    app_with_gemini, setup_firm_and_admin, staged_uploads,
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

mod sealed;
use sealed::*;

async fn assert_spoofed_and_oversized_rejected(app: &Application, admin: &User) {
    // 1. Spoofed PDF rejected by magic-byte sniffing.
    app.post("/erp/juridico/agentes")
        .acting_as(admin)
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
        .acting_as(admin)
        .header("accept", "application/json")
        .form([("prompt", "Analise este arquivo grande")])
        .attach("attachments", Attachment::from_data(too_big, "grande.pdf"))
        .await
        .assert_status(422);
}

async fn assert_excess_and_total_size_rejected(app: &Application, admin: &User) {
    // 3. More than 5 files rejected.
    app.post("/erp/juridico/agentes")
        .acting_as(admin)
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
        .acting_as(admin)
        .header("accept", "application/json")
        .form([("prompt", "Analise dois arquivos de 8 MB")])
        .attach("attachments", Attachment::from_data(eight_mb.clone(), "a.pdf"))
        .attach("attachments", Attachment::from_data(eight_mb, "b.pdf"))
        .await
        .assert_status(422);
}

#[laravel::test(app = app_with_gemini)]
async fn upload_validation_rejects_spoofed_oversized_and_excess_attachments(app: Application) -> laravel::Result<()> {
    let (_firm, admin) = setup_firm_and_admin().await?;
    let _disk = storage::fake(VAULT_DISK)?;
    let before_temp = staged_uploads();

    assert_spoofed_and_oversized_rejected(&app, &admin).await;
    assert_excess_and_total_size_rejected(&app, &admin).await;

    assert_eq!(staged_uploads(), before_temp);
    Ok(())
}

async fn assert_format_stored(
    app: &Application,
    admin: &User,
    bytes: &[u8],
    filename: &str,
    expected_mime: &str,
) -> laravel::Result<()> {
    app.post("/erp/juridico/agentes")
        .acting_as(admin)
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
        assert_format_stored(&app, &admin, bytes, filename, expected_mime).await?;
    }

    assert_eq!(staged_uploads(), before_temp);
    Ok(())
}

async fn foreign_firm_admin() -> laravel::Result<User> {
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
    Ok(admin_b)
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

    let admin_b = foreign_firm_admin().await?;

    app.post(format!("/erp/juridico/agentes/{}/runs", session.id))
        .acting_as(&admin_b)
        .form([("prompt", "Tentativa cross-firm")])
        .attach("attachments", Attachment::from_data(PDF.to_vec(), "doc.pdf"))
        .await
        .assert_status(404);

    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn sealed_case_attachments_are_never_sent_to_provider(app: Application) -> laravel::Result<()> {
    let (firm, admin) = setup_firm_and_admin().await?;
    let _disk = storage::fake(VAULT_DISK)?;

    let sealed_case = create_sealed_case(&firm).await?;
    assert_sealed_case_upload_rejected(&app, &admin, sealed_case.id).await;

    let (mut open_case, doc) = open_case_with_pdf(&firm, &admin).await?;
    let (session, run) = start_session_with_attachment_run(&firm, &admin, &doc).await?;

    let provider = RecordingProvider::default();
    assert_sealed_run_fails_closed(&provider, &admin, &mut open_case, run).await?;

    let approved_run = queue_approved_plan_run(&firm, &admin, &session, &doc).await?;
    assert_approved_run_fails_closed(&provider, &admin, approved_run).await?;

    Ok(())
}

async fn assert_json_empty_attachments_accepted(app: &Application, admin: &User) -> laravel::Result<()> {
    // 1. Create-session route accepts JSON with `"attachments": []` (Inertia form default when no files selected).
    app.post("/erp/juridico/agentes")
        .acting_as(admin)
        .json(serde_json::json!({
            "prompt": "Analise sem anexos",
            "routing_mode": "automatico",
            "attachments": [],
        }))
        .header("x-inertia", "true")
        .header("x-inertia-version", crate::common::inertia::asset_version(app).await)
        .await
        .assert_status(302);

    let session = AgentSession::query()
        .order_by(AgentSession::id.desc())
        .first_or_fail()
        .await?;

    // 2. Post-message route also accepts JSON with `"attachments": []`.
    app.post(format!("/erp/juridico/agentes/{}/runs", session.id))
        .acting_as(admin)
        .json(serde_json::json!({
            "prompt": "Continuar sem anexos",
            "routing_mode": "automatico",
            "attachments": [],
        }))
        .header("x-inertia", "true")
        .header("x-inertia-version", crate::common::inertia::asset_version(app).await)
        .await
        .assert_status(302);
    Ok(())
}

async fn assert_json_non_empty_rejected(app: &Application, admin: &User) {
    // 3. Non-empty array for `attachments` in JSON is still rejected with 400.
    app.post("/erp/juridico/agentes")
        .acting_as(admin)
        .json(serde_json::json!({
            "prompt": "Anexo inválido em JSON",
            "attachments": ["not-a-file"],
        }))
        .await
        .assert_status(400);

    // 4. Empty array on a non-file field is still rejected with 400.
    app.post("/erp/juridico/agentes")
        .acting_as(admin)
        .json(serde_json::json!({
            "prompt": "Campo escalar com array",
            "routing_mode": [],
        }))
        .await
        .assert_status(400);
}

#[laravel::test(app = app_with_ai_enabled_queued)]
async fn json_prompt_with_empty_attachments_array_succeeds_and_non_empty_is_rejected(
    app: Application,
) -> laravel::Result<()> {
    let (_firm, admin) = setup_firm_and_admin().await?;
    let _disk = storage::fake(VAULT_DISK)?;

    assert_json_empty_attachments_accepted(&app, &admin).await?;
    assert_json_non_empty_rejected(&app, &admin).await;

    Ok(())
}

async fn assert_agent_tables_empty() -> laravel::Result<()> {
    assert_eq!(AgentSession::query().count().await?, 0);
    assert_eq!(AgentRun::query().count().await?, 0);
    assert_eq!(VaultDocument::query().count().await?, 0);
    assert_eq!(AgentRunAttachment::query().count().await?, 0);
    assert_eq!(AgentMessageRecord::query().count().await?, 0);
    assert!(
        storage::disk(VAULT_DISK)?
            .all_files("firms")
            .try_next()
            .await?
            .is_none()
    );
    Ok(())
}

async fn assert_forced_tx_failure_rolls_back(app: &Application, admin: &User) -> laravel::Result<()> {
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
        .acting_as(admin)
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
    Ok(())
}

#[laravel::test(app = app_with_ai_enabled_queued)]
async fn agent_run_creation_is_atomic_on_invalid_second_file_and_forced_tx_failure(
    app: Application,
) -> laravel::Result<()> {
    let (_firm, admin) = setup_firm_and_admin().await?;
    let _disk = storage::fake(VAULT_DISK)?;

    // 1. Invalid second file must fail validation before creating any DB row or Vault object.
    app.post("/erp/juridico/agentes")
        .acting_as(&admin)
        .header("accept", "application/json")
        .form([("prompt", "Dois anexos, segundo inválido")])
        .attach("attachments", Attachment::from_data(PDF.to_vec(), "1.pdf"))
        .attach("attachments", Attachment::from_data(b"not a pdf".to_vec(), "2.pdf"))
        .await
        .assert_status(422);

    assert_agent_tables_empty().await?;

    assert_forced_tx_failure_rolls_back(&app, &admin).await?;

    assert_agent_tables_empty().await?;

    Ok(())
}
