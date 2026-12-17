use super::{
    JPEG, OGG, PDF, PNG, PREVIOUS_KEY, RecordingProvider, WEBM, app_with_ai_disabled, app_with_ai_enabled,
    app_with_previous_key, setup_firm_and_admin,
};
use app::config::filesystems::VAULT_DISK;
use app::models::{
    AgentMessageRecord, AgentRun, AgentRunAttachment, AgentSession, LegalCase, User, VaultAccessLog, VaultDocument,
};
use app::services::agent_runtime::{RuntimeBudgets, execute_run_with_budgets};
use app::services::agents::{ContentPart, DEFAULT_EMBEDDING_DIMENSIONS};
use app::services::rag::{self, SearchFilters};
use app::services::retention;
use app::services::vault::{self, NewDocument};
use laravel::crypt::{self, Cipher, Encrypter};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::civil;
use laravel::{db, storage};

#[laravel::test]
async fn multimodal_run_sends_inline_parts_and_records_id_mime_size_audit(_: Application) -> laravel::Result<()> {
    let (firm, admin) = setup_firm_and_admin().await?;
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
async fn transcription_respects_ai_gate_off(_: Application) -> laravel::Result<()> {
    let (firm, admin) = setup_firm_and_admin().await?;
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
async fn transcription_respects_sealed_cases_and_indexes_for_rag(_: Application) -> laravel::Result<()> {
    let (firm, admin) = setup_firm_and_admin().await?;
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
    let (firm, admin) = setup_firm_and_admin().await?;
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

#[laravel::test(app = app_with_ai_enabled)]
async fn chat_attachment_is_not_indexed_in_rag_and_is_erased_on_member_removal(_: Application) -> laravel::Result<()> {
    let (firm, admin) = setup_firm_and_admin().await?;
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
