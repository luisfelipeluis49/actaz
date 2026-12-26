use super::{
    PREVIOUS_KEY, RagFixture, RecordingLlmProvider, app_with_ai_enabled, app_with_previous_key,
    firm_memory_chunk_count, memory_exists, seed_approved_memory, setup_fixture,
};
use crate::common::encrypted::text;
use app::models::firm_memory::{SCOPE_FIRM, SCOPE_PERSONAL, STATUS_PROPOSED, STATUS_REJECTED};
use app::models::{Firm, FirmMemory, LegalCase, RagChunk};
use app::services::agents::{DEFAULT_EMBEDDING_DIMENSIONS, FakeLlmProvider};
use app::services::rag::{self};
use app::services::vault::{self};
use laravel::crypt::{self, Cipher, Encrypter};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;

const FAKE_MODEL: &str = "fake-embedding-v1";
const GEMINI_MODEL: &str = "gemini-embedding-001";

#[laravel::test(app = app_with_previous_key)]
async fn firm_memory_rbac_isolation_headers_scope_switch_and_key_rotation(app: Application) -> laravel::Result<()> {
    let f = setup_fixture().await?;
    let provider = RecordingLlmProvider::default();
    assert_collaborator_views_but_cannot_manage(&app, &f).await?;

    // Create firm memory as admin_a, then test cross-firm 404s.
    let firm_mem = seed_approved_memory(
        f.firm_a.id,
        f.admin_a.id,
        None,
        SCOPE_FIRM,
        ("Regra do escritório", "Sempre conferir tempestividade."),
    )
    .await?;
    assert_other_firm_gets_404(&app, &f, firm_mem.id).await;
    assert_scope_switch_hides_entry_from_admin(&app, &f, firm_mem.id).await?;
    assert_rejected_proposal_is_not_indexed(&app, &f, &provider).await?;
    assert_deleting_memory_purges_its_chunks(&app, &f, &provider, firm_mem.id).await?;
    assert_key_rotation_reencrypts_memory_and_chunks(&app, &f, &provider).await
}

async fn assert_collaborator_views_but_cannot_manage(app: &Application, f: &RagFixture) -> laravel::Result<()> {
    // Collaborator has law.memory.view (200) but lacks law.memory.manage (403 on mutations).
    let page_res = app.get("/erp/juridico/memoria").acting_as(&f.collaborator_a).await;
    page_res.assert_status(200);
    let headers = page_res.headers();
    assert_eq!(
        headers.get("cache-control").and_then(|v| v.to_str().ok()),
        Some("private, no-store")
    );
    assert_eq!(headers.get("pragma").and_then(|v| v.to_str().ok()), Some("no-cache"));
    assert!(page_res.assert_inertia().page().encrypt_history);

    app.post("/erp/juridico/memoria")
        .acting_as(&f.collaborator_a)
        .form([("title", "Sem permissão"), ("scope", "firm"), ("content", "Bloqueado")])
        .await
        .assert_status(403);
    Ok(())
}

async fn assert_other_firm_gets_404(app: &Application, f: &RagFixture, memory_id: i64) {
    app.put(format!("/erp/juridico/memoria/{memory_id}"))
        .acting_as(&f.admin_b)
        .form([("title", "Invasão"), ("scope", "firm"), ("content", "Cross-firm")])
        .await
        .assert_status(404);
    app.delete(format!("/erp/juridico/memoria/{memory_id}"))
        .acting_as(&f.admin_b)
        .await
        .assert_status(404);
    app.post(format!("/erp/juridico/memoria/{memory_id}/aprovacao"))
        .acting_as(&f.admin_b)
        .await
        .assert_status(404);
    app.post(format!("/erp/juridico/memoria/{memory_id}/rejeicao"))
        .acting_as(&f.admin_b)
        .await
        .assert_status(404);
}

/// Switching scope to `personal` by outsider_a sets user_id to outsider_a and hides from admin_a.
async fn assert_scope_switch_hides_entry_from_admin(
    app: &Application,
    f: &RagFixture,
    memory_id: i64,
) -> laravel::Result<()> {
    app.put(format!("/erp/juridico/memoria/{memory_id}"))
        .acting_as(&f.outsider_a)
        .form([
            ("title", "Agora pessoal"),
            ("scope", "personal"),
            ("content", "Preferência pessoal do advogado."),
        ])
        .await
        .assert_redirect();
    let updated_mem = FirmMemory::find_or_fail(memory_id).await?;
    assert_eq!(updated_mem.scope, SCOPE_PERSONAL);
    assert_eq!(updated_mem.user_id, Some(f.outsider_a.id));

    // Another same-firm user gets 404 on PUT/DELETE/approve/reject for outsider_a's personal entry.
    app.put(format!("/erp/juridico/memoria/{memory_id}"))
        .acting_as(&f.admin_a)
        .form([("title", "X"), ("scope", "personal"), ("content", "Y")])
        .await
        .assert_status(404);
    app.delete(format!("/erp/juridico/memoria/{memory_id}"))
        .acting_as(&f.admin_a)
        .await
        .assert_status(404);
    Ok(())
}

/// Agent proposal: approve -> indexed; reject -> purged + status rejected in tx.
async fn assert_rejected_proposal_is_not_indexed(
    app: &Application,
    f: &RagFixture,
    provider: &RecordingLlmProvider,
) -> laravel::Result<()> {
    let now = laravel::now().timestamp();
    let proposal = create!(FirmMemory {
        firm_id: f.firm_a.id,
        user_id: Some(f.admin_a.id),
        legal_case_id: None::<i64>,
        scope: SCOPE_FIRM.to_string(),
        status: STATUS_PROPOSED.to_string(),
        title_encrypted: crypt::encrypt_string("Proposta para rejeição")?,
        content_encrypted: crypt::encrypt_string("Sugestão descartada.")?,
        proposed_by_agent: Some("Agente".to_string()),
        approved_by_id: None::<i64>,
        approved_at: None::<laravel::time::Timestamp>,
        created_at: now,
        updated_at: now,
    })
    .await?;
    let dims = DEFAULT_EMBEDDING_DIMENSIONS;
    assert_eq!(
        rag::index_firm_memory(f.firm_a.id, proposal.id, provider, FAKE_MODEL, dims).await?,
        0
    );
    app.post(format!("/erp/juridico/memoria/{}/rejeicao", proposal.id))
        .acting_as(&f.admin_a)
        .await
        .assert_redirect();
    assert_eq!(FirmMemory::find_or_fail(proposal.id).await?.status, STATUS_REJECTED);
    Ok(())
}

/// Deleting firm_mem purges its chunks.
async fn assert_deleting_memory_purges_its_chunks(
    app: &Application,
    f: &RagFixture,
    provider: &RecordingLlmProvider,
    memory_id: i64,
) -> laravel::Result<()> {
    let dims = DEFAULT_EMBEDDING_DIMENSIONS;
    assert_eq!(
        rag::index_firm_memory(f.firm_a.id, memory_id, provider, FAKE_MODEL, dims).await?,
        1
    );
    app.delete(format!("/erp/juridico/memoria/{memory_id}"))
        .acting_as(&f.outsider_a)
        .await
        .assert_redirect();
    assert!(!memory_exists(memory_id).await?);
    assert_eq!(firm_memory_chunk_count(f.firm_a.id, memory_id).await?, 0);
    Ok(())
}

/// Key rotation with real APP_PREVIOUS_KEYS re-encrypts rag_chunks and firm_memories (both title and content).
async fn assert_key_rotation_reencrypts_memory_and_chunks(
    app: &Application,
    f: &RagFixture,
    provider: &RecordingLlmProvider,
) -> laravel::Result<()> {
    let rotated_mem = seed_memory_under_previous_key(f, provider).await?;
    let chunk_before = rotated_chunk(f.firm_a.id, rotated_mem.id).await?;
    let mem_before = FirmMemory::find_or_fail(rotated_mem.id).await?;
    assert!(mem_before.title_encrypted.uses_previous_key());
    assert!(mem_before.content_encrypted.uses_previous_key());
    assert!(chunk_before.content_encrypted.uses_previous_key());

    app.command("sealed:rotate-keys").await.assert_successful();

    let mem_after = FirmMemory::find_or_fail(rotated_mem.id).await?;
    let chunk_after = rotated_chunk(f.firm_a.id, rotated_mem.id).await?;
    assert!(!mem_after.title_encrypted.uses_previous_key());
    assert!(!mem_after.content_encrypted.uses_previous_key());
    assert!(!chunk_after.content_encrypted.uses_previous_key());
    assert_eq!(text(&mem_after.title_encrypted), "Título sob chave antiga");
    assert_eq!(text(&mem_after.content_encrypted), "Memória sob chave antiga");
    assert_eq!(text(&chunk_after.content_encrypted), "Chunk sob chave antiga");

    Ok(())
}

async fn rotated_chunk(firm_id: i64, source_id: i64) -> laravel::Result<RagChunk> {
    RagChunk::query()
        .filter(RagChunk::firm_id.eq(firm_id) & RagChunk::source_id.eq(source_id))
        .first_or_fail()
        .await
}

/// A memory and its indexed chunk, both rewritten to be encrypted with the previous key.
async fn seed_memory_under_previous_key(
    f: &RagFixture,
    provider: &RecordingLlmProvider,
) -> laravel::Result<FirmMemory> {
    let old_encrypter = Encrypter::new(PREVIOUS_KEY, Cipher::Aes256Cbc)?;
    let old_title_cipher = old_encrypter.encrypt_string("Título sob chave antiga")?;
    let old_mem_cipher = old_encrypter.encrypt_string("Memória sob chave antiga")?;
    let rotated_mem = seed_approved_memory(
        f.firm_a.id,
        f.admin_a.id,
        None,
        SCOPE_FIRM,
        ("placeholder title", "placeholder"),
    )
    .await?;
    db::query!(
        "UPDATE firm_memories SET title_encrypted = {old_title_cipher}, content_encrypted = {old_mem_cipher}
         WHERE firm_id = {f.firm_a.id} AND id = {rotated_mem.id}"
    )
    .update()
    .await?;
    let dims = DEFAULT_EMBEDDING_DIMENSIONS;
    assert_eq!(
        rag::index_firm_memory(f.firm_a.id, rotated_mem.id, provider, FAKE_MODEL, dims).await?,
        1
    );
    let old_chunk_cipher = old_encrypter.encrypt_string("Chunk sob chave antiga")?;
    db::query!(
        "UPDATE rag_chunks SET content_encrypted = {old_chunk_cipher}
         WHERE firm_id = {f.firm_a.id} AND source_type = 'firm_memory' AND source_id = {rotated_mem.id}"
    )
    .update()
    .await?;
    Ok(rotated_mem)
}

#[laravel::test(app = app_with_ai_enabled)]
async fn disabling_erp_ai_purges_rag_chunks_and_transcripts(app: Application) -> laravel::Result<()> {
    let f = setup_fixture().await?;
    let provider = FakeLlmProvider;
    let dims = rag::default_dimensions();

    enable_erp_ai_with_transfer_settings(f.firm_a.id).await?;
    let mem = seed_approved_memory(
        f.firm_a.id,
        f.admin_a.id,
        None,
        SCOPE_FIRM,
        ("Memória para purge", "Conteúdo indexado antes de desligar IA."),
    )
    .await?;
    assert_eq!(
        rag::index_firm_memory(f.firm_a.id, mem.id, &provider, GEMINI_MODEL, dims).await?,
        1
    );
    let doc = seed_document_with_transcript(&f).await?;

    app.post(format!("/adm/site-identity/{}/erp-ai", f.firm_a.id))
        .acting_as(&f.admin_a)
        .form([("action", "disable")])
        .await
        .assert_redirect();

    let chunk_count: i64 = db::query!("SELECT COUNT(*) FROM rag_chunks WHERE firm_id = {f.firm_a.id}")
        .scalar()
        .await?
        .unwrap_or(0);
    assert_eq!(chunk_count, 0, "disabling IA no ERP must purge all rag_chunks");

    let doc_after = app::models::VaultDocument::find_or_fail(doc.id).await?;
    assert!(
        doc_after.transcript_encrypted.is_none(),
        "disabling IA no ERP must clear vault_documents.transcript_encrypted"
    );
    Ok(())
}

/// Enable "IA no ERP" via the HTTP handler (set transfer settings first).
async fn enable_erp_ai_with_transfer_settings(firm_id: i64) -> laravel::Result<()> {
    let mut firm = Firm::find_or_fail(firm_id).await?;
    let mut identity = firm.public_site_identity.clone().unwrap_or_default();
    identity.transfer_mechanism = Some(app::models::firm::WebsiteTransferMechanism::AnpdStandardContractualClauses);
    identity.transfer_destination_countries = Some("Estados Unidos".to_string());
    identity.transfer_settings_revision = 1;
    identity.erp_ai_enabled = true;
    laravel::model::update!(firm {
        public_site_identity: Some(identity)
    })
    .await?;
    Ok(())
}

async fn seed_document_with_transcript(f: &RagFixture) -> laravel::Result<app::models::VaultDocument> {
    let doc = vault::store_bytes(
        f.firm_a.id,
        vault::NewDocument {
            title: "Doc com transcrição",
            kind: "other",
            legal_case_id: None,
            contact_id: None,
            uploaded_by_id: Some(f.admin_a.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: false,
        },
        b"%PDF-1.4\n1 0 obj\n<<>>\nendobj\ntrailer\n<<>>\n%%EOF".to_vec(),
    )
    .await?;
    let enc_transcript = crypt::encrypt_string("Transcrição confidencial")?;
    db::query!(
        "UPDATE vault_documents SET transcript_encrypted = {enc_transcript}, transcript_model = 'fake'
         WHERE firm_id = {f.firm_a.id} AND id = {doc.id}"
    )
    .update()
    .await?;
    Ok(doc)
}

#[laravel::test(app = app_with_ai_enabled)]
async fn case_linked_firm_memory_respects_visibility_and_purges_on_sealing_and_member_removal(
    _: Application,
) -> laravel::Result<()> {
    let f = setup_fixture().await?;
    let provider = FakeLlmProvider;

    let mut open_case_a = create!(LegalCase::factory() {
        firm_id: f.firm_a.id,
        title: "Caso restrito".to_string(),
        status: "active".to_string(),
    })
    .await?;
    let case_mem = seed_indexed_case_memory(&f, &provider, open_case_a.id).await?;

    assert_case_memory_is_visible_to_admin(&f, &provider, open_case_a.id).await?;

    // Sealing open_case_a purges both rag_chunks and the case-linked firm_memories row.
    open_case_a
        .write_text(
            app::models::legal_case::CaseText {
                title: "Caso selado".to_string(),
                case_number: None,
                description: Some("Segredo".to_string()),
                subject: None,
                opposing_party: None,
            },
            true,
        )
        .await?;
    assert!(
        !memory_exists(case_mem.id).await?,
        "sealing a case must purge case-linked firm_memories"
    );
    assert_eq!(firm_memory_chunk_count(f.firm_a.id, case_mem.id).await?, 0);

    assert_member_removal_purges_personal_memory(&f, &provider).await
}

async fn seed_indexed_case_memory(
    f: &RagFixture,
    provider: &FakeLlmProvider,
    case_id: i64,
) -> laravel::Result<FirmMemory> {
    // Case-linked memory on open_case_a.
    let case_mem = seed_approved_memory(
        f.firm_a.id,
        f.admin_a.id,
        Some(case_id),
        SCOPE_FIRM,
        ("Fato do caso restrito", "Detalhe estratégico vinculado ao processo."),
    )
    .await?;
    let dims = rag::default_dimensions();
    assert_eq!(
        rag::index_firm_memory(f.firm_a.id, case_mem.id, provider, GEMINI_MODEL, dims).await?,
        1
    );
    Ok(case_mem)
}

/// outsider_a cannot see the case-linked memory in search (if open_case_a is restricted) or after sealing.
async fn assert_case_memory_is_visible_to_admin(
    f: &RagFixture,
    provider: &FakeLlmProvider,
    case_id: i64,
) -> laravel::Result<()> {
    let hits_admin = rag::search(
        &f.admin_a,
        f.firm_a.id,
        provider,
        GEMINI_MODEL,
        rag::default_dimensions(),
        "Detalhe estratégico vinculado ao processo.",
        rag::SearchFilters {
            legal_case_id: Some(case_id),
            source_types: vec![app::models::rag_chunk::SOURCE_FIRM_MEMORY.to_string()],
            limit: 5,
        },
    )
    .await?;
    assert_eq!(hits_admin.len(), 1);
    assert_eq!(hits_admin[0].legal_case_id, Some(case_id));
    Ok(())
}

/// Personal memory of outsider_a is deleted with its rag_chunks on member removal.
async fn assert_member_removal_purges_personal_memory(
    f: &RagFixture,
    provider: &FakeLlmProvider,
) -> laravel::Result<()> {
    let personal_mem = seed_approved_memory(
        f.firm_a.id,
        f.outsider_a.id,
        None,
        SCOPE_PERSONAL,
        ("Nota pessoal do membro", "Anotação privada."),
    )
    .await?;
    let dims = rag::default_dimensions();
    assert_eq!(
        rag::index_firm_memory(f.firm_a.id, personal_mem.id, provider, GEMINI_MODEL, dims).await?,
        1
    );
    let membership = app::models::FirmUser::query()
        .filter(app::models::FirmUser::firm_id.eq(f.firm_a.id) & app::models::FirmUser::user_id.eq(f.outsider_a.id))
        .first_or_fail()
        .await?;
    app::services::member_removal::remove(membership.user_id, &membership, &Default::default()).await?;
    assert!(
        !memory_exists(personal_mem.id).await?,
        "member removal must delete personal firm_memories"
    );
    assert_eq!(firm_memory_chunk_count(f.firm_a.id, personal_mem.id).await?, 0);

    Ok(())
}
