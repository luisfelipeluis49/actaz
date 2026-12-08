use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Mutex;

use app::config::filesystems::VAULT_DISK;
use app::models::firm::{DEFAULT_WEBSITE_TRANSFER_DESTINATION, WebsiteTransferMechanism};
use app::models::{
    AgentMessageRecord, AgentRun, AgentRunAttachment, AgentSession, Firm, FirmUser, LegalCase, Profile, User,
    VaultAccessLog, VaultDocument,
};
use app::seeders;
use app::services::agent_runtime::{RuntimeBudgets, execute_run_with_budgets};
use app::services::agents::{
    AgentCompletion, BoxFuture, CompletionRequest, ContentPart, DEFAULT_EMBEDDING_DIMENSIONS, Embedding,
    EmbeddingRequest, FakeLlmProvider, LlmError, LlmProvider, TokenUsage,
};
use app::services::rag::{self, SearchFilters};
use app::services::retention;
use app::services::vault::{self, NewDocument};
use laravel::crypt::{self, Cipher, Encrypter};
use laravel::db;
use laravel::http::client::Attachment;
use laravel::model::{create, update};
use laravel::storage;
use laravel::stream::TryStreamExt;
use laravel::testing::prelude::*;
use laravel::time::civil;

const PDF: &[u8] = b"%PDF-1.7\n%binary\x80\x81\n%%EOF";
const JPEG: &[u8] = b"\xff\xd8\xff\xe0\x00\x10JFIF\x00\x01";
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR";
const WEBP: &[u8] = b"RIFF\x24\x00\x00\x00WEBPVP8 ";
const HEIC: &[u8] = b"\x00\x00\x00\x18ftypheic\x00\x00\x00\x00heic";
const MP3: &[u8] = b"ID3\x03\x00\x00\x00\x00\x00\x00";
const WAV: &[u8] = b"RIFF\x24\x00\x00\x00WAVEfmt ";
const M4A: &[u8] = b"\x00\x00\x00\x18ftypM4A \x00\x00\x00\x00M4A ";
const OGG: &[u8] = b"OggS\x00\x02\x00\x00\x00\x00\x00\x00\x00\x00";
const WEBM: &[u8] = b"\x1a\x45\xdf\xa3\x9f\x42\x86\x81\x01webm";

const PREVIOUS_KEY: &str = "test-only-old-key-for-multimodal";

#[derive(Default)]
struct RecordingProvider {
    inner: FakeLlmProvider,
    requests: Mutex<Vec<CompletionRequest>>,
    transcript_reply: Mutex<Option<String>>,
}

impl RecordingProvider {
    fn with_transcript(reply: &str) -> Self {
        Self {
            inner: FakeLlmProvider,
            requests: Mutex::new(Vec::new()),
            transcript_reply: Mutex::new(Some(reply.to_string())),
        }
    }

    fn captured(&self) -> Vec<CompletionRequest> {
        self.requests.lock().unwrap().clone()
    }
}

impl LlmProvider for RecordingProvider {
    fn complete<'a>(&'a self, request: &'a CompletionRequest) -> BoxFuture<'a, Result<AgentCompletion, LlmError>> {
        self.requests.lock().unwrap().push(request.clone());
        let reply = self.transcript_reply.lock().unwrap().clone();
        if let Some(text) = reply {
            return Box::pin(async move {
                Ok(AgentCompletion {
                    content: text,
                    provider: "fake".to_string(),
                    model: "fake-fast-v1".to_string(),
                    tool_calls: Vec::new(),
                    citations: Vec::new(),
                    finish_reason: Some("completed".to_string()),
                    usage: Some(TokenUsage {
                        input_tokens: Some(15),
                        output_tokens: Some(25),
                        thought_tokens: None,
                        total_tokens: Some(40),
                    }),
                    request_id: Some("req-multimodal".to_string()),
                    continuation: None,
                })
            });
        }
        self.inner.complete(request)
    }

    fn embed<'a>(&'a self, request: &'a EmbeddingRequest) -> BoxFuture<'a, Result<Embedding, LlmError>> {
        self.inner.embed(request)
    }
}

fn app_with_ai_enabled_queued() -> Application {
    app::testing::configure()
        .with_env("GEMINI_API_KEY", "synthetic-test-key")
        .with_env("GEMINI_PAID_SERVICES", "true")
        .with_env("QUEUE_CONNECTION", "database")
        .create()
}

fn app_with_ai_enabled() -> Application {
    app::testing::configure()
        .with_env("GEMINI_API_KEY", "synthetic-test-key")
        .with_env("GEMINI_PAID_SERVICES", "true")
        .create()
}

fn app_with_ai_disabled() -> Application {
    app::testing::configure()
        .with_env("GEMINI_API_KEY", "")
        .with_env("GEMINI_PAID_SERVICES", "false")
        .create()
}

fn app_with_previous_key() -> Application {
    app::testing::configure()
        .with_env("APP_CIPHER", "AES-256-CBC")
        .with_env("APP_PREVIOUS_KEYS", PREVIOUS_KEY)
        .with_env("GEMINI_API_KEY", "synthetic-test-key")
        .with_env("GEMINI_PAID_SERVICES", "true")
        .create()
}

fn staged_uploads() -> BTreeSet<PathBuf> {
    std::fs::read_dir(std::env::temp_dir())
        .expect("read temporary directory")
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("laravel-upload-"))
        })
        .collect()
}

async fn setup_firm_and_admin(app: &Application) -> laravel::Result<(Firm, User)> {
    app.seed(seeders::database).await;
    let mut firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?;
    let admin = User::query()
        .filter(User::email.eq("admin@gammarogoncalves.com.br"))
        .first_or_fail()
        .await?;

    let mut identity = firm.published_site_identity().cloned().unwrap_or_default();
    identity.transfer_mechanism = Some(WebsiteTransferMechanism::AnpdStandardContractualClauses);
    identity.transfer_destination_countries = Some(DEFAULT_WEBSITE_TRANSFER_DESTINATION.to_string());
    identity.erp_ai_enabled = true;
    identity.erp_ai_confirmed_on = Some("2026-12-05".to_string());
    identity.erp_ai_confirmed_by = Some(admin.id);
    identity.erp_ai_auto_run_read_only = true;
    update!(firm {
        public_site_identity: Some(identity),
    })
    .await?;

    Ok((firm, admin))
}

#[laravel::test(app = app_with_ai_enabled)]
async fn upload_validation_rejects_spoofed_oversized_and_excess_attachments(app: Application) -> laravel::Result<()> {
    let (_firm, admin) = setup_firm_and_admin(&app).await?;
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
    let (_firm, admin) = setup_firm_and_admin(&app).await?;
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
    let (firm_a, admin_a) = setup_firm_and_admin(&app).await?;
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
    let (firm, admin) = setup_firm_and_admin(&app).await?;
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

#[laravel::test]
async fn multimodal_run_sends_inline_parts_and_records_id_mime_size_audit(app: Application) -> laravel::Result<()> {
    let (firm, admin) = setup_firm_and_admin(&app).await?;
    let _disk = storage::fake(VAULT_DISK)?;

    let doc_pdf = vault::store_attachment_bytes(
        firm.id,
        NewDocument {
            title: "Contrato",
            kind: "other",
            legal_case_id: None,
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
    let doc_audio = vault::store_attachment_bytes(
        firm.id,
        NewDocument {
            title: "Gravação",
            kind: "other",
            legal_case_id: None,
            contact_id: None,
            uploaded_by_id: Some(admin.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        WEBM.to_vec(),
        Some("audio/webm"),
    )
    .await?;

    let session = create!(AgentSession {
        firm_id: firm.id,
        user_id: admin.id,
        legal_case_id: None,
        title_encrypted: "Sessão multimodal".to_string(),
    })
    .await?;
    let run = create!(AgentRun {
        firm_id: firm.id,
        session_id: session.id,
        user_id: admin.id,
        legal_case_id: None,
        status: "queued".to_string(),
        prompt_encrypted: "Resuma o PDF e o áudio".to_string(),
        token_budget: 50_000,
        tokens_used: 0,
    })
    .await?;
    for doc in [&doc_pdf, &doc_audio] {
        create!(AgentRunAttachment {
            firm_id: firm.id,
            session_id: session.id,
            run_id: run.id,
            vault_document_id: doc.id,
            mime_type: doc.mime_type.clone(),
            size_bytes: doc.size_bytes,
        })
        .await?;
    }

    let provider = RecordingProvider::default();
    let finished = execute_run_with_budgets(&provider, &admin, run, RuntimeBudgets::default()).await?;
    assert_eq!(finished.status, "completed");

    let requests = provider.captured();
    assert!(!requests.is_empty());
    let has_document_and_audio = requests.iter().any(|req| {
        req.turns.iter().any(|turn| match turn {
            app::services::agents::AgentTurn::Message(msg) => {
                msg.parts
                    .iter()
                    .any(|p| matches!(p, ContentPart::Document { mime_type, .. } if mime_type == "application/pdf"))
                    && msg
                        .parts
                        .iter()
                        .any(|p| matches!(p, ContentPart::Audio { mime_type, .. } if mime_type == "audio/webm"))
            }
            _ => false,
        })
    });
    assert!(
        has_document_and_audio,
        "provider should receive inline Document and Audio parts"
    );

    let messages = AgentMessageRecord::query()
        .filter(AgentMessageRecord::firm_id.eq(firm.id) & AgentMessageRecord::run_id.eq(finished.id))
        .get()
        .await?;
    let audited = messages
        .iter()
        .filter_map(|m| m.attachments_json.as_deref())
        .collect::<Vec<_>>();
    assert!(
        !audited.is_empty(),
        "LLM call message must record attachment audit JSON"
    );
    for json_str in audited {
        assert!(json_str.contains(&doc_pdf.id.to_string()));
        assert!(json_str.contains("application/pdf"));
        assert!(json_str.contains(&doc_audio.id.to_string()));
        assert!(json_str.contains("audio/webm"));
        assert!(!json_str.contains("Contrato"));
        assert!(!json_str.contains("Gravação"));
    }

    let download_log = VaultAccessLog::query()
        .filter(VaultAccessLog::document_id.eq(doc_pdf.id) & VaultAccessLog::action.eq("download"))
        .first()
        .await?;
    assert!(download_log.is_some());

    Ok(())
}

#[laravel::test(app = app_with_ai_disabled)]
async fn transcription_respects_ai_gate_off(app: Application) -> laravel::Result<()> {
    let (firm, admin) = setup_firm_and_admin(&app).await?;
    let _disk = storage::fake(VAULT_DISK)?;
    let img = vault::store_attachment_bytes(
        firm.id,
        NewDocument {
            title: "Comprovante escaneado",
            kind: "evidence",
            legal_case_id: None,
            contact_id: None,
            uploaded_by_id: Some(admin.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        PNG.to_vec(),
        Some("image/png"),
    )
    .await?;

    let provider_off = RecordingProvider::with_transcript("Texto OCR");
    assert!(!rag::transcribe_vault_document(firm.id, img.id, &provider_off).await?);
    assert!(provider_off.captured().is_empty());
    Ok(())
}

#[laravel::test(app = app_with_ai_enabled)]
async fn transcription_respects_sealed_cases_and_indexes_for_rag(app: Application) -> laravel::Result<()> {
    let (firm, admin) = setup_firm_and_admin(&app).await?;
    let _disk = storage::fake(VAULT_DISK)?;

    let mut sealed_case = create!(LegalCase::factory() { firm_id: firm.id }).await?;
    let mut sealed_text = sealed_case.text();
    sealed_text.title = "Sigiloso".to_string();
    sealed_case.write_text(sealed_text, true).await?;

    let sealed_img = vault::store_attachment_bytes(
        firm.id,
        NewDocument {
            title: "Imagem sigilosa",
            kind: "evidence",
            legal_case_id: Some(sealed_case.id),
            contact_id: None,
            uploaded_by_id: Some(admin.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        JPEG.to_vec(),
        Some("image/jpeg"),
    )
    .await?;

    let provider_sealed = RecordingProvider::with_transcript("Não deve rodar");
    assert!(!rag::transcribe_vault_document(firm.id, sealed_img.id, &provider_sealed).await?);
    assert!(provider_sealed.captured().is_empty());

    // 3. AI gate on + unsealed image -> transcribes, stores encrypted, and indexes into RAG.
    let open_img = vault::store_attachment_bytes(
        firm.id,
        NewDocument {
            title: "Ata de audiência digitalizada",
            kind: "evidence",
            legal_case_id: None,
            contact_id: None,
            uploaded_by_id: Some(admin.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        PNG.to_vec(),
        Some("image/png"),
    )
    .await?;

    let provider_on = RecordingProvider::with_transcript("Termo de audiência trabalhista com acordo homologado.");
    assert!(rag::transcribe_vault_document(firm.id, open_img.id, &provider_on).await?);
    assert_eq!(provider_on.captured().len(), 1);

    let reloaded = VaultDocument::find_or_fail(open_img.id).await?;
    assert_eq!(
        reloaded.transcript_encrypted.as_ref().map(|t| t.as_str()),
        Some("Termo de audiência trabalhista com acordo homologado.")
    );

    let indexed = rag::index_vault_document(
        firm.id,
        open_img.id,
        &provider_on,
        "fake-embed-v1",
        DEFAULT_EMBEDDING_DIMENSIONS,
    )
    .await?;
    assert!(indexed > 0);

    let hits = rag::search(
        &admin,
        firm.id,
        &provider_on,
        "fake-embed-v1",
        DEFAULT_EMBEDDING_DIMENSIONS,
        "acordo homologado",
        SearchFilters::default(),
    )
    .await?;
    assert!(hits.iter().any(|h| h.source_id == open_img.id));

    // Disabling AI for the firm (`rag::purge_firm`) clears stored transcripts too.
    rag::purge_firm(firm.id).await?;
    let after_disable = VaultDocument::find_or_fail(open_img.id).await?;
    assert!(after_disable.transcript_encrypted.is_none());
    assert!(after_disable.transcript_model.is_none());
    assert!(after_disable.transcribed_at.is_none());

    Ok(())
}

#[laravel::test(app = app_with_previous_key)]
async fn transcript_is_rotated_on_key_rotation_and_cleared_on_erasure(app: Application) -> laravel::Result<()> {
    let (firm, admin) = setup_firm_and_admin(&app).await?;
    let _disk = storage::fake(VAULT_DISK)?;

    let mut expired_case = create!(LegalCase::factory() {
        firm_id: firm.id,
        status: "archived",
        closed_on: Some(civil::date(2019, 1, 1)),
    })
    .await?;
    let mut text = expired_case.text();
    text.title = "Caso antigo para eliminação".to_string();
    expired_case.write_text(text, false).await?;

    let doc = vault::store_attachment_bytes(
        firm.id,
        NewDocument {
            title: "Áudio da audiência",
            kind: "evidence",
            legal_case_id: Some(expired_case.id),
            contact_id: None,
            uploaded_by_id: Some(admin.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        OGG.to_vec(),
        Some("audio/ogg"),
    )
    .await?;

    // Encrypt transcript using PREVIOUS_KEY to verify sealed:rotate-keys re-wraps it.
    let old_encrypter = Encrypter::new(PREVIOUS_KEY.as_bytes(), Cipher::Aes256Cbc)?;
    let old_ciphertext = old_encrypter.encrypt_string("Transcrição confidencial antiga")?;
    let firm_id = firm.id;
    let doc_id = doc.id;
    db::query!(
        "UPDATE vault_documents SET transcript_encrypted = {old_ciphertext}, transcript_model = 'gemini-3.5-flash-lite', transcribed_at = now()
         WHERE firm_id = {firm_id} AND id = {doc_id}"
    )
    .update()
    .await?;

    let before = VaultDocument::find_or_fail(doc.id).await?;
    assert!(before.transcript_encrypted.as_ref().unwrap().uses_previous_key());

    app.command("sealed:rotate-keys").await.assert_successful();

    let after_rotate = VaultDocument::find_or_fail(doc.id).await?;
    let rotated_transcript = after_rotate.transcript_encrypted.as_ref().unwrap();
    assert!(!rotated_transcript.uses_previous_key());
    assert_eq!(rotated_transcript.as_str(), "Transcrição confidencial antiga");

    // Case erasure clears transcript_encrypted, transcript_model, and transcribed_at.
    let _ = crypt::encrypt_string("dummy")?;
    let report = retention::purge_case(civil::date(2026, 12, 5), &expired_case).await?;
    assert_eq!(report.vault_documents_erased, 1);

    let after_erase = VaultDocument::find_or_fail(doc.id).await?;
    assert!(after_erase.erased_at.is_some());
    assert!(after_erase.transcript_encrypted.is_none());
    assert!(after_erase.transcript_model.is_none());
    assert!(after_erase.transcribed_at.is_none());

    Ok(())
}

#[laravel::test(app = app_with_ai_enabled_queued)]
async fn json_prompt_with_empty_attachments_array_succeeds_and_non_empty_is_rejected(
    app: Application,
) -> laravel::Result<()> {
    let (_firm, admin) = setup_firm_and_admin(&app).await?;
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
    let (_firm, admin) = setup_firm_and_admin(&app).await?;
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

#[laravel::test(app = app_with_ai_enabled)]
async fn chat_attachment_is_not_indexed_in_rag_and_is_erased_on_member_removal(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin) = setup_firm_and_admin(&app).await?;
    let _disk = storage::fake(VAULT_DISK)?;
    let lawyer = User::query()
        .filter(User::email.eq("autonomo@gammarogoncalves.com.br"))
        .first()
        .await?
        .expect("autonomo");

    let doc = vault::store_attachment_bytes(
        firm.id,
        NewDocument {
            title: "Anexo do Assistente",
            kind: "other",
            legal_case_id: None,
            contact_id: None,
            uploaded_by_id: Some(lawyer.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        b"%PDF-1.4\n1 0 obj\n<<>>\nendobj\ntrailer\n<<>>\n%%EOF".to_vec(),
        Some("application/pdf"),
    )
    .await?;

    let session = create!(app::models::AgentSession {
        firm_id: firm.id,
        user_id: lawyer.id,
        legal_case_id: None::<i64>,
        title_encrypted: "Sessão com anexo".to_string(),
    })
    .await?;
    let run = create!(app::models::AgentRun {
        firm_id: firm.id,
        session_id: session.id,
        user_id: lawyer.id,
        legal_case_id: None::<i64>,
        status: "completed".to_string(),
        prompt_encrypted: "Analisar anexo".to_string(),
        token_budget: 10_000,
        tokens_used: 0,
    })
    .await?;
    create!(app::models::AgentRunAttachment {
        firm_id: firm.id,
        session_id: session.id,
        run_id: run.id,
        vault_document_id: doc.id,
        mime_type: doc.mime_type.clone(),
        size_bytes: doc.size_bytes,
    })
    .await?;

    // Even if IndexRagSource / index_vault_document runs directly, chat attachments are never indexed into RAG.
    let indexed = rag::index_vault_document(
        firm.id,
        doc.id,
        &app::services::agents::FakeLlmProvider,
        "fake-embed-v1",
        DEFAULT_EMBEDDING_DIMENSIONS,
    )
    .await?;
    assert_eq!(indexed, 0);

    let chunk_count: i64 = db::query!(
        "SELECT COUNT(*) FROM rag_chunks WHERE firm_id = {firm.id} AND source_type = 'vault_document' AND source_id = {doc.id}"
    )
    .scalar()
    .await?
    .unwrap_or(0);
    assert_eq!(chunk_count, 0);

    // Member removal erases the run attachment's Vault document (ADR 0047 erasure).
    let membership = app::models::FirmUser::query()
        .filter(app::models::FirmUser::firm_id.eq(firm.id) & app::models::FirmUser::user_id.eq(lawyer.id))
        .first_or_fail()
        .await?;
    let _ = admin;
    app::services::member_removal::remove(&membership).await?;

    let erased_doc = VaultDocument::find_or_fail(doc.id).await?;
    assert!(erased_doc.erased_at.is_some());
    assert!(erased_doc.deleted_at.is_some());
    assert!(erased_doc.data_key_encrypted.is_empty());

    Ok(())
}
