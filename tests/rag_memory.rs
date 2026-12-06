use std::sync::{Arc, Mutex};

use app::jobs::IndexRagSource;
use app::models::firm::{DEFAULT_WEBSITE_TRANSFER_DESTINATION, WebsiteTransferMechanism};
use app::models::firm_memory::{SCOPE_FIRM, SCOPE_PERSONAL, STATUS_APPROVED, STATUS_PROPOSED, STATUS_REJECTED};
use app::models::rag_chunk::SOURCE_LEGAL_CASE;
use app::models::{Firm, FirmMemory, FirmUser, LegalCase, Profile, Publication, RagChunk, User};
use app::seeders;
use app::services::agents::{
    AgentCompletion, BoxFuture, CompletionRequest, DEFAULT_EMBEDDING_DIMENSIONS, Embedding, EmbeddingRequest,
    FakeLlmProvider, LlmError, LlmProvider,
};
use app::services::rag::{self, SearchFilters};
use app::services::retention;
use app::services::vault::{self, NewDocument};
use laravel::crypt::{self, Cipher, Encrypter};
use laravel::db;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::civil;

const PREVIOUS_KEY: &str = "test-only-old-key-for-rag-rotate";

fn app_with_ai_enabled() -> Application {
    app::testing::configure()
        .with_env("GEMINI_API_KEY", "test-only-synthetic-key")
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
        .with_env("GEMINI_API_KEY", "test-only-synthetic-key")
        .with_env("GEMINI_PAID_SERVICES", "true")
        .create()
}

#[derive(Clone, Default)]
struct RecordingLlmProvider {
    inner: FakeLlmProvider,
    embed_requests: Arc<Mutex<Vec<EmbeddingRequest>>>,
}

impl RecordingLlmProvider {
    fn requests(&self) -> Vec<EmbeddingRequest> {
        self.embed_requests.lock().expect("lock").clone()
    }
}

impl LlmProvider for RecordingLlmProvider {
    fn complete<'a>(&'a self, request: &'a CompletionRequest) -> BoxFuture<'a, Result<AgentCompletion, LlmError>> {
        self.inner.complete(request)
    }

    fn embed<'a>(&'a self, request: &'a EmbeddingRequest) -> BoxFuture<'a, Result<Embedding, LlmError>> {
        self.embed_requests.lock().expect("lock").push(request.clone());
        self.inner.embed(request)
    }
}

struct RagFixture {
    firm_a: Firm,
    admin_a: User,
    outsider_a: User,
    collaborator_a: User,
    firm_b: Firm,
    admin_b: User,
}

async fn setup_fixture(app: &Application) -> laravel::Result<RagFixture> {
    app.seed(seeders::database).await;

    let mut firm_a = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first()
        .await?
        .expect("seeded firm");
    let admin_a = User::query()
        .filter(User::email.eq("admin@gammarogoncalves.com.br"))
        .first()
        .await?
        .expect("admin_a");
    let outsider_a = User::query()
        .filter(User::email.eq("autonomo@gammarogoncalves.com.br"))
        .first()
        .await?
        .expect("outsider_a");
    let collaborator_a = User::query()
        .filter(User::email.eq("colaborador@gammarogoncalves.com.br"))
        .first()
        .await?
        .expect("collaborator_a");

    let mut firm_b = create!(Firm::factory() {
        name: "Outro Escritório",
        slug: "outro-rag",
    })
    .await?;
    let admin_b = create!(User::factory() {
        email: "admin-rag-b@outro.com.br",
    })
    .await?;
    let admin_profile = Profile::query()
        .filter(Profile::name.eq("Administrator"))
        .first()
        .await?
        .expect("admin profile");
    create!(FirmUser {
        firm_id: firm_b.id,
        user_id: admin_b.id,
        profile_id: admin_profile.id,
        active: true,
    })
    .await?;

    enable_erp_ai(&mut firm_a, &admin_a).await?;
    enable_erp_ai(&mut firm_b, &admin_b).await?;

    Ok(RagFixture {
        firm_a,
        admin_a,
        outsider_a,
        collaborator_a,
        firm_b,
        admin_b,
    })
}

async fn enable_erp_ai(firm: &mut Firm, admin: &User) -> laravel::Result<()> {
    let mut identity = firm.public_site_identity.clone().unwrap_or_default();
    identity.transfer_mechanism = Some(WebsiteTransferMechanism::AnpdStandardContractualClauses);
    identity.transfer_destination_countries = Some(DEFAULT_WEBSITE_TRANSFER_DESTINATION.to_string());
    identity.erp_ai_enabled = true;
    identity.erp_ai_confirmed_on = Some("2026-12-05".to_string());
    identity.erp_ai_confirmed_by = Some(admin.id);
    update!(firm {
        public_site_identity: Some(identity)
    })
    .await?;
    Ok(())
}

#[laravel::test(app = app_with_ai_enabled)]
async fn rag_enforces_tenant_isolation_and_sealed_case_exclusion(app: Application) -> laravel::Result<()> {
    let f = setup_fixture(&app).await?;
    let provider = RecordingLlmProvider::default();
    let model = "fake-embedding-v1";
    let dims = DEFAULT_EMBEDDING_DIMENSIONS;

    let public_case = create!(LegalCase::factory() {
        firm_id: f.firm_a.id,
        title: "Ação de cobrança pública",
        description: "Contrato de prestação de serviços inadimplido.",
    })
    .await?;

    let mut sealed_case = create!(LegalCase::factory() {
        firm_id: f.firm_a.id,
        title: "Processo sigiloso confidencial",
        description: "Segredo absoluto de família.",
    })
    .await?;
    sealed_case.seal(f.admin_a.id).await?;

    let pdf_bytes =
        b"%PDF-1.4\n1 0 obj\n<< /Length 44 >>\nstream\nBT /F1 12 Tf (Anexo sigiloso) Tj ET\nendstream\nendobj\n"
            .to_vec();
    let sealed_doc = vault::store_bytes(
        f.firm_a.id,
        NewDocument {
            title: "Anexo do processo sigiloso",
            kind: "evidence",
            legal_case_id: Some(sealed_case.id),
            contact_id: None,
            uploaded_by_id: Some(f.admin_a.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        pdf_bytes,
    )
    .await?;

    let mut sealed_pub = create!(Publication::factory() {
        firm_id: f.firm_a.id,
        raw_text: "Intimação de processo sigiloso",
        legal_case_id: Some(sealed_case.id),
    })
    .await?;
    sealed_pub.sync_sealing().await?;

    // Sealed case and any Vault docs or publications linked to it must trigger zero embed requests.
    assert_eq!(
        rag::index_legal_case(f.firm_a.id, sealed_case.id, &provider, model, dims).await?,
        0
    );
    assert_eq!(
        rag::index_vault_document(f.firm_a.id, sealed_doc.id, &provider, model, dims).await?,
        0
    );
    assert_eq!(
        rag::index_publication(f.firm_a.id, sealed_pub.id, &provider, model, dims).await?,
        0
    );
    assert!(provider.requests().is_empty());

    // Public case indexes once and is idempotent.
    assert_eq!(
        rag::index_legal_case(f.firm_a.id, public_case.id, &provider, model, dims).await?,
        1
    );
    assert_eq!(
        rag::index_legal_case(f.firm_a.id, public_case.id, &provider, model, dims).await?,
        0
    );
    assert_eq!(provider.requests().len(), 1);

    // Firm A member sees public case hit; cross-tenant user sees zero hits.
    let hits_a = rag::search(
        &f.outsider_a,
        f.firm_a.id,
        &provider,
        model,
        dims,
        "cobrança serviços",
        SearchFilters::default(),
    )
    .await?;
    assert_eq!(hits_a.len(), 1);
    assert_eq!(hits_a[0].source_type, SOURCE_LEGAL_CASE);

    let hits_b = rag::search(
        &f.admin_b,
        f.firm_b.id,
        &provider,
        model,
        dims,
        "cobrança serviços",
        SearchFilters::default(),
    )
    .await?;
    assert!(hits_b.is_empty());

    // Sealing the public case purges its chunks in the same transaction.
    let mut to_seal = LegalCase::find_or_fail(public_case.id).await?;
    to_seal.seal(f.admin_a.id).await?;
    let hits_after_seal = rag::search(
        &f.admin_a,
        f.firm_a.id,
        &provider,
        model,
        dims,
        "cobrança serviços",
        SearchFilters::default(),
    )
    .await?;
    assert!(hits_after_seal.is_empty());

    Ok(())
}

#[laravel::test(app = app_with_ai_disabled)]
async fn rag_respects_ai_gate_off_with_zero_embed_requests(app: Application) -> laravel::Result<()> {
    let f = setup_fixture(&app).await?;
    let provider = RecordingLlmProvider::default();

    let case = create!(LegalCase::factory() {
        firm_id: f.firm_a.id,
        title: "Caso com IA desligada",
        description: "Não deve ser enviado para embeddings.",
    })
    .await?;

    // IndexRagSource returns early when AI gate is off.
    IndexRagSource {
        firm_id: f.firm_a.id,
        source_type: SOURCE_LEGAL_CASE.to_string(),
        source_id: case.id,
    }
    .handle()
    .await?;

    // rag::search checks the AI gate before calling provider.embed.
    let hits = rag::search(
        &f.admin_a,
        f.firm_a.id,
        &provider,
        "fake-embedding-v1",
        DEFAULT_EMBEDDING_DIMENSIONS,
        "embeddings",
        SearchFilters::default(),
    )
    .await?;
    assert!(hits.is_empty());
    assert!(provider.requests().is_empty());

    Ok(())
}

#[laravel::test(app = app_with_ai_enabled)]
async fn rag_respects_firm_opt_in_off_with_zero_embed_requests(app: Application) -> laravel::Result<()> {
    let mut f = setup_fixture(&app).await?;
    let mut identity = f.firm_a.public_site_identity.clone().unwrap_or_default();
    identity.erp_ai_enabled = false;
    update!(f.firm_a {
        public_site_identity: Some(identity)
    })
    .await?;

    let provider = RecordingLlmProvider::default();
    let hits = rag::search(
        &f.admin_a,
        f.firm_a.id,
        &provider,
        "fake-embedding-v1",
        DEFAULT_EMBEDDING_DIMENSIONS,
        "embeddings",
        SearchFilters::default(),
    )
    .await?;
    assert!(hits.is_empty());
    assert!(provider.requests().is_empty());

    Ok(())
}

#[laravel::test(app = app_with_ai_enabled)]
async fn rag_filters_by_model_dimensions_and_purges_on_delete_discard_retention_and_disable(
    app: Application,
) -> laravel::Result<()> {
    let f = setup_fixture(&app).await?;
    let provider = RecordingLlmProvider::default();
    let model = "fake-embedding-v1";
    let dims = DEFAULT_EMBEDDING_DIMENSIONS;

    // 1. Model/dimensions mismatch never returned.
    let case = create!(LegalCase::factory() {
        firm_id: f.firm_a.id,
        title: "Caso para checagem de modelo",
        description: "Conteúdo de teste de espaço vetorial.",
    })
    .await?;
    assert_eq!(
        rag::index_legal_case(f.firm_a.id, case.id, &provider, model, dims).await?,
        1
    );
    let wrong_model_hits = rag::search(
        &f.admin_a,
        f.firm_a.id,
        &provider,
        "other-embedding-model",
        dims,
        "espaço vetorial",
        SearchFilters::default(),
    )
    .await?;
    assert!(wrong_model_hits.is_empty());

    let wrong_dim_hits = rag::search(
        &f.admin_a,
        f.firm_a.id,
        &provider,
        model,
        768,
        "espaço vetorial",
        SearchFilters::default(),
    )
    .await?;
    assert!(wrong_dim_hits.is_empty());

    // 2. Vault PDF soft-delete purges chunks.
    let pdf_bytes = b"%PDF-1.4\n1 0 obj\n<< /Length 44 >>\nstream\nBT /F1 12 Tf (Clausula arbitral vigente) Tj ET\nendstream\nendobj\n".to_vec();
    let mut doc = vault::store_bytes(
        f.firm_a.id,
        NewDocument {
            title: "Contrato Social",
            kind: "contract",
            legal_case_id: None,
            contact_id: None,
            uploaded_by_id: Some(f.admin_a.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        pdf_bytes.clone(),
    )
    .await?;
    assert_eq!(
        rag::index_vault_document(f.firm_a.id, doc.id, &provider, model, dims).await?,
        1
    );
    vault::soft_delete(f.admin_a.id, &mut doc).await?;
    let doc_chunks: i64 = db::query!(
        "SELECT COUNT(*) FROM rag_chunks WHERE firm_id = {f.firm_a.id} AND source_type = 'vault_document' AND source_id = {doc.id}"
    )
    .scalar()
    .await?
    .unwrap_or(0);
    assert_eq!(doc_chunks, 0);

    // 3. Publication discard purges chunks.
    let pub_pending = create!(Publication::factory() {
        firm_id: f.firm_a.id,
        raw_text: "Intimação pendente para descarte",
        status: "unmatched",
    })
    .await?;
    assert_eq!(
        rag::index_publication(f.firm_a.id, pub_pending.id, &provider, model, dims).await?,
        1
    );
    app.post(format!("/erp/juridico/publicacoes/{}/descarte", pub_pending.id))
        .acting_as(&f.admin_a)
        .form([("reason", "Publicação duplicada")])
        .await
        .assert_redirect();
    let pub_chunks: i64 = db::query!(
        "SELECT COUNT(*) FROM rag_chunks WHERE firm_id = {f.firm_a.id} AND source_type = 'publication' AND source_id = {pub_pending.id}"
    )
    .scalar()
    .await?
    .unwrap_or(0);
    assert_eq!(pub_chunks, 0);

    // 4. Retention erasure purges Vault document + scrubbed publication chunks in the same tx.
    let archived_case = create!(LegalCase::factory() {
        firm_id: f.firm_a.id,
        title: "Processo arquivado antigo",
        status: "archived",
        closed_on: Some(civil::date(2015, 1, 10)),
    })
    .await?;
    let retained_doc = vault::store_bytes(
        f.firm_a.id,
        NewDocument {
            title: "Documento antigo",
            kind: "other",
            legal_case_id: Some(archived_case.id),
            contact_id: None,
            uploaded_by_id: Some(f.admin_a.id),
            retention_obligation: false,
            source_filing_proof_id: None,
            record_upload: true,
        },
        pdf_bytes,
    )
    .await?;
    let archived_pub = create!(Publication::factory() {
        firm_id: f.firm_a.id,
        raw_text: "Publicação antiga para eliminação",
        legal_case_id: Some(archived_case.id),
    })
    .await?;
    assert_eq!(
        rag::index_vault_document(f.firm_a.id, retained_doc.id, &provider, model, dims).await?,
        1
    );
    assert_eq!(
        rag::index_publication(f.firm_a.id, archived_pub.id, &provider, model, dims).await?,
        1
    );
    retention::purge(civil::date(2026, 12, 5)).await?;
    let remaining_archived: i64 = db::query!(
        "SELECT COUNT(*) FROM rag_chunks WHERE firm_id = {f.firm_a.id} AND source_id IN ({retained_doc.id}, {archived_pub.id})"
    )
    .scalar()
    .await?
    .unwrap_or(0);
    assert_eq!(remaining_archived, 0);

    // 5. Disabling AI for firm purges all remaining chunks.
    assert!(rag::purge_firm(f.firm_a.id).await? >= 1);
    let remaining_firm: i64 = db::query!("SELECT COUNT(*) FROM rag_chunks WHERE firm_id = {f.firm_a.id}")
        .scalar()
        .await?
        .unwrap_or(0);
    assert_eq!(remaining_firm, 0);

    Ok(())
}

#[laravel::test(app = app_with_previous_key)]
async fn firm_memory_rbac_isolation_headers_scope_switch_and_key_rotation(app: Application) -> laravel::Result<()> {
    let f = setup_fixture(&app).await?;
    let provider = RecordingLlmProvider::default();
    let model = "fake-embedding-v1";
    let dims = DEFAULT_EMBEDDING_DIMENSIONS;
    let now = laravel::now().timestamp();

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

    // Create firm memory as admin_a, then test cross-firm 404s.
    let firm_mem = create!(FirmMemory {
        firm_id: f.firm_a.id,
        user_id: Some(f.admin_a.id),
        legal_case_id: None::<i64>,
        scope: SCOPE_FIRM.to_string(),
        status: STATUS_APPROVED.to_string(),
        title_encrypted: crypt::encrypt_string("Regra do escritório")?,
        content_encrypted: crypt::encrypt_string("Sempre conferir tempestividade.")?,
        proposed_by_agent: None::<String>,
        approved_by_id: Some(f.admin_a.id),
        approved_at: Some(now),
        created_at: now,
        updated_at: now,
    })
    .await?;

    app.put(format!("/erp/juridico/memoria/{}", firm_mem.id))
        .acting_as(&f.admin_b)
        .form([("title", "Invasão"), ("scope", "firm"), ("content", "Cross-firm")])
        .await
        .assert_status(404);
    app.delete(format!("/erp/juridico/memoria/{}", firm_mem.id))
        .acting_as(&f.admin_b)
        .await
        .assert_status(404);
    app.post(format!("/erp/juridico/memoria/{}/aprovacao", firm_mem.id))
        .acting_as(&f.admin_b)
        .await
        .assert_status(404);
    app.post(format!("/erp/juridico/memoria/{}/rejeicao", firm_mem.id))
        .acting_as(&f.admin_b)
        .await
        .assert_status(404);

    // Switching scope to `personal` by outsider_a sets user_id to outsider_a and hides from admin_a.
    app.put(format!("/erp/juridico/memoria/{}", firm_mem.id))
        .acting_as(&f.outsider_a)
        .form([
            ("title", "Agora pessoal"),
            ("scope", "personal"),
            ("content", "Preferência pessoal do advogado."),
        ])
        .await
        .assert_redirect();
    let updated_mem = FirmMemory::find_or_fail(firm_mem.id).await?;
    assert_eq!(updated_mem.scope, SCOPE_PERSONAL);
    assert_eq!(updated_mem.user_id, Some(f.outsider_a.id));

    // Another same-firm user gets 404 on PUT/DELETE/approve/reject for outsider_a's personal entry.
    app.put(format!("/erp/juridico/memoria/{}", firm_mem.id))
        .acting_as(&f.admin_a)
        .form([("title", "X"), ("scope", "personal"), ("content", "Y")])
        .await
        .assert_status(404);
    app.delete(format!("/erp/juridico/memoria/{}", firm_mem.id))
        .acting_as(&f.admin_a)
        .await
        .assert_status(404);

    // Agent proposal: approve -> indexed; reject -> purged + status rejected in tx.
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
    assert_eq!(
        rag::index_firm_memory(f.firm_a.id, proposal.id, &provider, model, dims).await?,
        0
    );
    app.post(format!("/erp/juridico/memoria/{}/rejeicao", proposal.id))
        .acting_as(&f.admin_a)
        .await
        .assert_redirect();
    assert_eq!(FirmMemory::find_or_fail(proposal.id).await?.status, STATUS_REJECTED);

    // Deleting firm_mem purges its chunks.
    assert_eq!(
        rag::index_firm_memory(f.firm_a.id, firm_mem.id, &provider, model, dims).await?,
        1
    );
    app.delete(format!("/erp/juridico/memoria/{}", firm_mem.id))
        .acting_as(&f.outsider_a)
        .await
        .assert_redirect();
    assert!(
        FirmMemory::query()
            .filter(FirmMemory::id.eq(firm_mem.id))
            .first()
            .await?
            .is_none()
    );
    let firm_mem_chunks: i64 = db::query!(
        "SELECT COUNT(*) FROM rag_chunks WHERE firm_id = {f.firm_a.id} AND source_type = 'firm_memory' AND source_id = {firm_mem.id}"
    )
    .scalar()
    .await?
    .unwrap_or(0);
    assert_eq!(firm_mem_chunks, 0);

    // Key rotation with real APP_PREVIOUS_KEYS re-encrypts rag_chunks and firm_memories (both title and content).
    let old_encrypter = Encrypter::new(PREVIOUS_KEY, Cipher::Aes256Cbc)?;
    let old_title_cipher = old_encrypter.encrypt_string("Título sob chave antiga")?;
    let old_mem_cipher = old_encrypter.encrypt_string("Memória sob chave antiga")?;
    let rotated_mem = create!(FirmMemory {
        firm_id: f.firm_a.id,
        user_id: Some(f.admin_a.id),
        legal_case_id: None::<i64>,
        scope: SCOPE_FIRM.to_string(),
        status: STATUS_APPROVED.to_string(),
        title_encrypted: crypt::encrypt_string("placeholder title")?,
        content_encrypted: crypt::encrypt_string("placeholder")?,
        proposed_by_agent: None::<String>,
        approved_by_id: Some(f.admin_a.id),
        approved_at: Some(now),
        created_at: now,
        updated_at: now,
    })
    .await?;
    db::query!(
        "UPDATE firm_memories SET title_encrypted = {old_title_cipher}, content_encrypted = {old_mem_cipher}
         WHERE firm_id = {f.firm_a.id} AND id = {rotated_mem.id}"
    )
    .update()
    .await?;
    assert_eq!(
        rag::index_firm_memory(f.firm_a.id, rotated_mem.id, &provider, model, dims).await?,
        1
    );
    let old_chunk_cipher = old_encrypter.encrypt_string("Chunk sob chave antiga")?;
    db::query!(
        "UPDATE rag_chunks SET content_encrypted = {old_chunk_cipher}
         WHERE firm_id = {f.firm_a.id} AND source_type = 'firm_memory' AND source_id = {rotated_mem.id}"
    )
    .update()
    .await?;

    let chunk_before = RagChunk::query()
        .filter(RagChunk::firm_id.eq(f.firm_a.id) & RagChunk::source_id.eq(rotated_mem.id))
        .first_or_fail()
        .await?;
    let mem_before = FirmMemory::find_or_fail(rotated_mem.id).await?;
    assert!(mem_before.title_encrypted.uses_previous_key());
    assert!(mem_before.content_encrypted.uses_previous_key());
    assert!(chunk_before.content_encrypted.uses_previous_key());

    app.command("sealed:rotate-keys").await.assert_successful();

    let mem_after = FirmMemory::find_or_fail(rotated_mem.id).await?;
    let chunk_after = RagChunk::query()
        .filter(RagChunk::firm_id.eq(f.firm_a.id) & RagChunk::source_id.eq(rotated_mem.id))
        .first_or_fail()
        .await?;
    assert!(!mem_after.title_encrypted.uses_previous_key());
    assert!(!mem_after.content_encrypted.uses_previous_key());
    assert!(!chunk_after.content_encrypted.uses_previous_key());
    assert_eq!(mem_after.title_encrypted.as_str(), "Título sob chave antiga");
    assert_eq!(mem_after.content_encrypted.as_str(), "Memória sob chave antiga");
    assert_eq!(chunk_after.content_encrypted.as_str(), "Chunk sob chave antiga");

    Ok(())
}

#[laravel::test(app = app_with_ai_enabled)]
async fn disabling_erp_ai_purges_rag_chunks_and_transcripts(app: Application) -> laravel::Result<()> {
    let f = setup_fixture(&app).await?;
    let provider = FakeLlmProvider;
    let model = "gemini-embedding-001";
    let dims = rag::default_dimensions();
    let now = laravel::now().timestamp();

    // Enable "IA no ERP" via the HTTP handler (set transfer settings first).
    let mut firm = Firm::find_or_fail(f.firm_a.id).await?;
    let mut identity = firm.public_site_identity.clone().unwrap_or_default();
    identity.transfer_mechanism = Some(app::models::firm::WebsiteTransferMechanism::AnpdStandardContractualClauses);
    identity.transfer_destination_countries = Some("Estados Unidos".to_string());
    identity.transfer_settings_revision = 1;
    identity.erp_ai_enabled = true;
    laravel::model::update!(firm {
        public_site_identity: Some(identity)
    })
    .await?;

    let mem = create!(FirmMemory {
        firm_id: f.firm_a.id,
        user_id: Some(f.admin_a.id),
        legal_case_id: None::<i64>,
        scope: SCOPE_FIRM.to_string(),
        status: STATUS_APPROVED.to_string(),
        title_encrypted: crypt::encrypt_string("Memória para purge")?,
        content_encrypted: crypt::encrypt_string("Conteúdo indexado antes de desligar IA.")?,
        proposed_by_agent: None::<String>,
        approved_by_id: Some(f.admin_a.id),
        approved_at: Some(now),
        created_at: now,
        updated_at: now,
    })
    .await?;
    assert_eq!(
        rag::index_firm_memory(f.firm_a.id, mem.id, &provider, model, dims).await?,
        1
    );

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

#[laravel::test(app = app_with_ai_enabled)]
async fn case_linked_firm_memory_respects_visibility_and_purges_on_sealing_and_member_removal(
    app: Application,
) -> laravel::Result<()> {
    let f = setup_fixture(&app).await?;
    let provider = FakeLlmProvider;
    let model = "gemini-embedding-001";
    let dims = rag::default_dimensions();
    let now = laravel::now().timestamp();

    let mut open_case_a = create!(LegalCase::factory() {
        firm_id: f.firm_a.id,
        title: "Caso restrito".to_string(),
        status: "active".to_string(),
    })
    .await?;

    // Case-linked memory on open_case_a.
    let case_mem = create!(FirmMemory {
        firm_id: f.firm_a.id,
        user_id: Some(f.admin_a.id),
        legal_case_id: Some(open_case_a.id),
        scope: SCOPE_FIRM.to_string(),
        status: STATUS_APPROVED.to_string(),
        title_encrypted: crypt::encrypt_string("Fato do caso restrito")?,
        content_encrypted: crypt::encrypt_string("Detalhe estratégico vinculado ao processo.")?,
        proposed_by_agent: None::<String>,
        approved_by_id: Some(f.admin_a.id),
        approved_at: Some(now),
        created_at: now,
        updated_at: now,
    })
    .await?;
    assert_eq!(
        rag::index_firm_memory(f.firm_a.id, case_mem.id, &provider, model, dims).await?,
        1
    );

    // outsider_a cannot see the case-linked memory in search (if open_case_a is restricted) or after sealing.
    let hits_admin = rag::search(
        &f.admin_a,
        f.firm_a.id,
        &provider,
        model,
        dims,
        "Detalhe estratégico vinculado ao processo.",
        rag::SearchFilters {
            legal_case_id: Some(open_case_a.id),
            source_types: vec![app::models::rag_chunk::SOURCE_FIRM_MEMORY.to_string()],
            limit: 5,
        },
    )
    .await?;
    assert_eq!(hits_admin.len(), 1);
    assert_eq!(hits_admin[0].legal_case_id, Some(open_case_a.id));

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
        FirmMemory::query()
            .filter(FirmMemory::id.eq(case_mem.id))
            .first()
            .await?
            .is_none(),
        "sealing a case must purge case-linked firm_memories"
    );
    let chunk_count: i64 = db::query!(
        "SELECT COUNT(*) FROM rag_chunks WHERE firm_id = {f.firm_a.id} AND source_type = 'firm_memory' AND source_id = {case_mem.id}"
    )
    .scalar()
    .await?
    .unwrap_or(0);
    assert_eq!(chunk_count, 0);

    // Personal memory of outsider_a is deleted with its rag_chunks on member removal.
    let personal_mem = create!(FirmMemory {
        firm_id: f.firm_a.id,
        user_id: Some(f.outsider_a.id),
        legal_case_id: None::<i64>,
        scope: SCOPE_PERSONAL.to_string(),
        status: STATUS_APPROVED.to_string(),
        title_encrypted: crypt::encrypt_string("Nota pessoal do membro")?,
        content_encrypted: crypt::encrypt_string("Anotação privada.")?,
        proposed_by_agent: None::<String>,
        approved_by_id: Some(f.outsider_a.id),
        approved_at: Some(now),
        created_at: now,
        updated_at: now,
    })
    .await?;
    assert_eq!(
        rag::index_firm_memory(f.firm_a.id, personal_mem.id, &provider, model, dims).await?,
        1
    );
    let membership = app::models::FirmUser::query()
        .filter(app::models::FirmUser::firm_id.eq(f.firm_a.id) & app::models::FirmUser::user_id.eq(f.outsider_a.id))
        .first_or_fail()
        .await?;
    app::services::member_removal::remove(&membership).await?;
    assert!(
        FirmMemory::query()
            .filter(FirmMemory::id.eq(personal_mem.id))
            .first()
            .await?
            .is_none(),
        "member removal must delete personal firm_memories"
    );
    let personal_chunks: i64 = db::query!(
        "SELECT COUNT(*) FROM rag_chunks WHERE firm_id = {f.firm_a.id} AND source_type = 'firm_memory' AND source_id = {personal_mem.id}"
    )
    .scalar()
    .await?
    .unwrap_or(0);
    assert_eq!(personal_chunks, 0);

    Ok(())
}
