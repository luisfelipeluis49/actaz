//! PII redaction gate on every non-runtime LLM path (#213, ADR 0075): routing classifier, website assistant,
//! RAG index and query embeddings, Vault transcription, and document validation. Each test hands the service a
//! provider built by `factory::wrap` over a capturing fake, as the jobs do, and greps what the fake saw.

use std::sync::Arc;

use app::config::filesystems::VAULT_DISK;
use app::models::{Contact, DocumentRequirement, Firm, LegalCase, User, VaultDocument};
use app::services::agent_routing::{self, FirmMonthlyUsage, FirmRoutingSettings};
use app::services::agent_runtime::RuntimeLlmOverride;
use app::services::agents::{AgentTurn, ContentPart, DEFAULT_EMBEDDING_DIMENSIONS, LlmProvider};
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

const MODEL: &str = "fake-embedding-v1";

/// True when the first request carried a part for which `is_media` holds (bytes pass through, ADR 0075).
fn first_request_has(capture: &Capture, is_media: fn(&ContentPart) -> bool) -> bool {
    capture.requests()[0]
        .turns
        .iter()
        .any(|turn| matches!(turn, AgentTurn::Message(m) if m.parts.iter().any(is_media)))
}

async fn case_with_identifiers(firm: &Firm) -> laravel::Result<LegalCase> {
    create!(LegalCase::factory() {
        firm_id: firm.id,
        title: "Caso com identificadores",
        description: sentence(),
    })
    .await
}

async fn rag_setup(app: &Application) -> laravel::Result<(Firm, User, Arc<Capture>)> {
    let (firm, admin) = seeded_firm_and_admin(app).await?;
    Ok((firm, admin, Arc::new(Capture::default())))
}

#[laravel::test(app = app_with_gemini)]
async fn rag_index_embeddings_are_redacted_and_stored_text_is_not(app: Application) -> laravel::Result<()> {
    let (firm, _admin, capture) = rag_setup(&app).await?;
    let case = case_with_identifiers(&firm).await?;
    let provider = wrapped(&capture);
    let indexed =
        rag::index_legal_case(firm.id, case.id, provider.as_ref(), MODEL, DEFAULT_EMBEDDING_DIMENSIONS).await?;
    assert!(indexed > 0);
    assert_redacted(&capture);
    let reloaded = LegalCase::find_or_fail(case.id).await?;
    assert!(
        reloaded.description.unwrap_or_default().contains(CPF),
        "stored text stays unredacted"
    );
    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn rag_query_embedding_is_redacted(app: Application) -> laravel::Result<()> {
    let (firm, admin, capture) = rag_setup(&app).await?;
    let provider = wrapped(&capture);
    let filters = SearchFilters::default();
    rag::search(
        &admin,
        firm.id,
        provider.as_ref(),
        MODEL,
        DEFAULT_EMBEDDING_DIMENSIONS,
        &sentence(),
        filters,
    )
    .await?;
    assert_eq!(capture.embeds().len(), 1, "the query was embedded");
    assert_redacted(&capture);
    Ok(())
}

fn transcribing_capture() -> Arc<Capture> {
    Arc::new(Capture::scripted([completion(&format!(
        "Ficha do cliente, CPF {CPF}."
    ))]))
}

async fn stored_image(firm: &Firm, admin: &User) -> laravel::Result<VaultDocument> {
    let new = NewDocument {
        title: "Ficha digitalizada",
        kind: "evidence",
        legal_case_id: None,
        contact_id: None,
        uploaded_by_id: Some(admin.id),
        retention_obligation: false,
        source_filing_proof_id: None,
        record_upload: true,
    };
    vault::store_attachment_bytes(firm.id, new, PNG.to_vec(), Some("image/png")).await
}

#[laravel::test(app = app_with_gemini)]
async fn vault_transcription_keeps_media_and_restores_the_transcript(app: Application) -> laravel::Result<()> {
    let (firm, admin) = seeded_firm_and_admin(&app).await?;
    let _disk = storage::fake(VAULT_DISK)?;
    let image = stored_image(&firm, &admin).await?;
    let capture = transcribing_capture();

    assert!(rag::transcribe_vault_document(firm.id, image.id, wrapped(&capture).as_ref()).await?);

    assert!(first_request_has(&capture, |p| matches!(p, ContentPart::Image { .. })));
    let stored = VaultDocument::find_or_fail(image.id).await?;
    let transcript = stored.transcript_encrypted.as_ref().unwrap().as_str().to_string();
    assert!(transcript.contains(CPF), "transcript holds the real value");
    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn transcript_text_is_redacted_when_embedded(app: Application) -> laravel::Result<()> {
    let (firm, admin) = seeded_firm_and_admin(&app).await?;
    let _disk = storage::fake(VAULT_DISK)?;
    let image = stored_image(&firm, &admin).await?;
    let capture = transcribing_capture();
    let provider = wrapped(&capture);

    rag::transcribe_vault_document(firm.id, image.id, provider.as_ref()).await?;
    rag::index_vault_document(
        firm.id,
        image.id,
        provider.as_ref(),
        MODEL,
        DEFAULT_EMBEDDING_DIMENSIONS,
    )
    .await?;

    assert_redacted(&capture);
    Ok(())
}

async fn requirement_for(
    firm: &Firm,
    admin: &User,
    case: &LegalCase,
    contact: &Contact,
) -> laravel::Result<DocumentRequirement> {
    create!(DocumentRequirement {
        firm_id: firm.id,
        legal_case_id: case.id,
        contact_id: contact.id,
        label_encrypted: crypt::encrypt_string("CNH")?,
        expected_kind: "rg_cnh".to_string(),
        status: "pendente".to_string(),
        manual_validation: false,
        created_by_id: Some(admin.id),
    })
    .await
}

async fn pdf_for(firm: &Firm, admin: &User, case: &LegalCase, contact: &Contact) -> laravel::Result<VaultDocument> {
    let new = NewDocument {
        title: "Documento",
        kind: "other",
        legal_case_id: Some(case.id),
        contact_id: Some(contact.id),
        uploaded_by_id: Some(admin.id),
        retention_obligation: false,
        source_filing_proof_id: None,
        record_upload: true,
    };
    let pdf = b"%PDF-1.4\n1 0 obj<</Type/Catalog>>endobj\ntrailer<</Root 1 0 R>>\n%%EOF".to_vec();
    vault::store_bytes(firm.id, new, pdf).await
}

/// Runs the validation job over a contact whose name holds a CPF; returns what the provider saw.
async fn validated_capture(app: &Application) -> laravel::Result<Arc<Capture>> {
    let (firm, admin) = seeded_firm_and_admin(app).await?;
    let contact = create!(Contact::factory() { firm_id: firm.id, name: format!("Maria CPF {CPF}") }).await?;
    let case = create!(LegalCase::factory() { firm_id: firm.id, contact_id: Some(contact.id) }).await?;
    let mut requirement = requirement_for(&firm, &admin, &case, &contact).await?;
    let document = pdf_for(&firm, &admin, &case, &contact).await?;
    let capture = Arc::new(Capture::default());
    app.swap(RuntimeLlmOverride(Some(Arc::clone(&capture) as Arc<dyn LlmProvider>)));
    app::services::document_validation::validate(&admin, &mut requirement, &document).await?;
    Ok(capture)
}

#[laravel::test(app = app_with_gemini)]
async fn document_validation_redacts_text_parts(app: Application) -> laravel::Result<()> {
    let capture = validated_capture(&app).await?;
    assert!(
        !capture.requests().is_empty(),
        "the validation job reached the provider"
    );
    assert_redacted(&capture);
    Ok(())
}

#[laravel::test(app = app_with_gemini)]
async fn document_validation_keeps_the_media(app: Application) -> laravel::Result<()> {
    let capture = validated_capture(&app).await?;
    assert!(first_request_has(&capture, |p| matches!(
        p,
        ContentPart::Document { .. }
    )));
    Ok(())
}
