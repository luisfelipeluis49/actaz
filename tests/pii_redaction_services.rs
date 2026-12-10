//! PII redaction gate on every non-runtime LLM path (#213, ADR 0075): routing classifier, website assistant,
//! RAG index and query embeddings, Vault transcription, and document validation. Each test hands the service a
//! provider built by `factory::wrap` over a capturing fake, as the jobs do, and greps what the fake saw.

use std::sync::Arc;

use app::config::filesystems::VAULT_DISK;
use app::models::{Contact, DocumentRequirement, LegalCase, VaultDocument};
use app::services::agent_routing::{self, FirmMonthlyUsage, FirmRoutingSettings};
use app::services::agent_runtime::RuntimeLlmOverride;
use app::services::agents::{ContentPart, DEFAULT_EMBEDDING_DIMENSIONS, LlmProvider};
use app::services::pii_redaction::factory;
use app::services::rag::{self, SearchFilters};
use app::services::site_assistant::{self, Turn};
use app::services::vault::{self, NewDocument};
use laravel::crypt;
use laravel::model::create;
use laravel::storage;
use laravel::testing::prelude::*;

#[path = "common/pii_support.rs"]
mod pii_support;
use pii_support::{CPF, Capture, completion, seeded_firm_and_admin, sentence};

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR";

fn app_with_gemini() -> Application {
    app::testing::configure()
        .with_env("GEMINI_API_KEY", "synthetic-test-key")
        .with_env("GEMINI_PAID_SERVICES", "true")
        .create()
}

fn wrapped(capture: &Arc<Capture>) -> Arc<dyn LlmProvider> {
    factory::wrap(Arc::clone(capture) as Arc<dyn LlmProvider>)
}

fn assert_redacted(capture: &Capture) {
    capture.assert_clean();
    assert!(
        capture.everything_sent().contains("[CPF_1]"),
        "the placeholder, not the value, was sent"
    );
}

#[laravel::test(app = app_with_gemini)]
async fn routing_classifier_sees_only_placeholders(_app: Application) -> laravel::Result<()> {
    let firm = create!(app::models::Firm::factory() {}).await?;
    let capture = Arc::new(Capture::default());
    let settings = FirmRoutingSettings::from_firm(&firm);
    let _ = agent_routing::classify_prompt(
        wrapped(&capture).as_ref(),
        &sentence(),
        false,
        &settings,
        &FirmMonthlyUsage::default(),
    )
    .await;
    assert_eq!(capture.requests().len(), 1);
    assert_redacted(&capture);
    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn website_assistant_redacts_question_and_history_and_restores_the_reply(
    _app: Application,
) -> laravel::Result<()> {
    let capture = Arc::new(Capture::scripted([completion("Anotei [CPF_1], obrigado.")]));
    let history = vec![Turn {
        from_visitor: true,
        content: format!("Meu CPF é {CPF}"),
    }];
    let reply = site_assistant::reply(
        wrapped(&capture).as_ref(),
        "Você é o assistente.".to_string(),
        &history,
        &sentence(),
    )
    .await?;
    assert_redacted(&capture);
    assert_eq!(reply.content, format!("Anotei {CPF}, obrigado."));
    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn rag_index_and_query_embeddings_are_redacted_one_way(app: Application) -> laravel::Result<()> {
    let (firm, admin) = seeded_firm_and_admin(&app).await?;
    let case = create!(LegalCase::factory() {
        firm_id: firm.id,
        title: "Caso com identificadores",
        description: sentence(),
    })
    .await?;
    let capture = Arc::new(Capture::default());
    let provider = wrapped(&capture);
    let model = "fake-embedding-v1";

    let indexed =
        rag::index_legal_case(firm.id, case.id, provider.as_ref(), model, DEFAULT_EMBEDDING_DIMENSIONS).await?;
    assert!(indexed > 0);
    let indexed_texts = capture.embeds().len();
    rag::search(
        &admin,
        firm.id,
        provider.as_ref(),
        model,
        DEFAULT_EMBEDDING_DIMENSIONS,
        &sentence(),
        SearchFilters::default(),
    )
    .await?;
    assert!(capture.embeds().len() > indexed_texts, "the query was embedded too");
    assert_redacted(&capture);

    let reloaded = LegalCase::find_or_fail(case.id).await?;
    assert!(
        reloaded.description.unwrap_or_default().contains(CPF),
        "stored text stays unredacted"
    );
    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn vault_transcription_redacts_text_keeps_media_and_restores_the_transcript(
    app: Application,
) -> laravel::Result<()> {
    let (firm, admin) = seeded_firm_and_admin(&app).await?;
    let _disk = storage::fake(VAULT_DISK)?;
    let image = vault::store_attachment_bytes(
        firm.id,
        NewDocument {
            title: "Ficha digitalizada",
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
    let capture = Arc::new(Capture::scripted([completion(&format!(
        "Ficha do cliente, CPF {CPF}."
    ))]));
    let provider = wrapped(&capture);

    assert!(rag::transcribe_vault_document(firm.id, image.id, provider.as_ref()).await?);
    let parts = capture.requests()[0].turns.iter().any(|turn| {
        matches!(turn, app::services::agents::AgentTurn::Message(m) if m.parts.iter().any(|p| matches!(p, ContentPart::Image { .. })))
    });
    assert!(parts, "image bytes pass through (ADR 0075 media decision)");
    let stored = VaultDocument::find_or_fail(image.id).await?;
    assert!(
        stored.transcript_encrypted.as_ref().unwrap().as_str().contains(CPF),
        "transcript holds the real value"
    );

    rag::index_vault_document(
        firm.id,
        image.id,
        provider.as_ref(),
        "fake-embedding-v1",
        DEFAULT_EMBEDDING_DIMENSIONS,
    )
    .await?;
    assert_redacted(&capture);
    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn document_validation_redacts_text_parts_and_keeps_the_media(app: Application) -> laravel::Result<()> {
    let (firm, admin) = seeded_firm_and_admin(&app).await?;
    let contact = create!(Contact::factory() { firm_id: firm.id, name: format!("Maria CPF {CPF}") }).await?;
    let case = create!(LegalCase::factory() { firm_id: firm.id, contact_id: Some(contact.id) }).await?;
    let mut requirement = create!(DocumentRequirement {
        firm_id: firm.id,
        legal_case_id: case.id,
        contact_id: contact.id,
        vault_document_id: None::<i64>,
        label_encrypted: crypt::encrypt_string("CNH")?,
        expected_kind: "rg_cnh".to_string(),
        max_age_days: None::<i32>,
        status: "pendente".to_string(),
        manual_validation: false,
        reviewed_by_id: None::<i64>,
        reviewed_at: None::<laravel::time::Timestamp>,
        review_notes_encrypted: None::<crypt::Encrypted<String>>,
        created_by_id: Some(admin.id),
    })
    .await?;
    let document = vault::store_bytes(
        firm.id,
        NewDocument {
            title: "Documento",
            kind: "other",
            legal_case_id: Some(case.id),
            contact_id: Some(contact.id),
            uploaded_by_id: Some(admin.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        b"%PDF-1.4\n1 0 obj<</Type/Catalog>>endobj\ntrailer<</Root 1 0 R>>\n%%EOF".to_vec(),
    )
    .await?;
    let capture = Arc::new(Capture::default());
    app.swap(RuntimeLlmOverride(Some(Arc::clone(&capture) as Arc<dyn LlmProvider>)));

    app::services::document_validation::validate(&admin, &mut requirement, &document).await?;

    assert!(
        !capture.requests().is_empty(),
        "the validation job reached the provider"
    );
    assert_redacted(&capture);
    let media = capture.requests()[0].turns.iter().any(|turn| {
        matches!(turn, app::services::agents::AgentTurn::Message(m) if m.parts.iter().any(|p| matches!(p, ContentPart::Document { .. })))
    });
    assert!(media, "the document bytes pass through (ADR 0075 media decision)");
    Ok(())
}
