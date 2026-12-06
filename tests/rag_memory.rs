use app::models::firm_memory::{SCOPE_FIRM, SCOPE_PERSONAL, STATUS_APPROVED, STATUS_PROPOSED};
use app::models::rag_chunk::{SOURCE_FIRM_MEMORY, SOURCE_LEGAL_CASE, SOURCE_VAULT_DOCUMENT};
use app::models::{Firm, FirmMemory, FirmUser, LegalCase, Profile, User};
use app::seeders;
use app::services::agents::{DEFAULT_EMBEDDING_DIMENSIONS, FakeLlmProvider};
use app::services::rag::{self, SearchFilters};
use app::services::vault::{self, NewDocument};
use laravel::crypt;
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;

struct RagFixture {
    firm_a: Firm,
    admin_a: User,
    outsider_a: User,
    firm_b: Firm,
    admin_b: User,
}

async fn setup_fixture(app: &Application) -> laravel::Result<RagFixture> {
    app.seed(seeders::database).await;

    let firm_a = Firm::query()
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

    let firm_b = create!(Firm::factory() {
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

    Ok(RagFixture {
        firm_a,
        admin_a,
        outsider_a,
        firm_b,
        admin_b,
    })
}

#[laravel::test]
async fn rag_enforces_tenant_isolation_and_sealed_case_exclusion(app: Application) -> laravel::Result<()> {
    let f = setup_fixture(&app).await?;
    let provider = FakeLlmProvider;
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

    let indexed_public = rag::index_legal_case(f.firm_a.id, public_case.id, &provider, model, dims).await?;
    assert_eq!(indexed_public, 1);

    // Idempotent re-index returns 0.
    let reindexed = rag::index_legal_case(f.firm_a.id, public_case.id, &provider, model, dims).await?;
    assert_eq!(reindexed, 0);

    // Sealed case is never indexed.
    let indexed_sealed = rag::index_legal_case(f.firm_a.id, sealed_case.id, &provider, model, dims).await?;
    assert_eq!(indexed_sealed, 0);

    // Firm A member sees public case hit.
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
    assert_eq!(hits_a[0].source_id, public_case.id);

    // Cross-tenant user sees zero hits.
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

    // Sealing the public case purges its chunks immediately.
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

#[laravel::test]
async fn rag_indexes_vault_pdf_and_purges_on_soft_delete_and_firm_disable(app: Application) -> laravel::Result<()> {
    let f = setup_fixture(&app).await?;
    let provider = FakeLlmProvider;
    let model = "fake-embedding-v1";
    let dims = DEFAULT_EMBEDDING_DIMENSIONS;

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
        pdf_bytes,
    )
    .await?;

    let count = rag::index_vault_document(f.firm_a.id, doc.id, &provider, model, dims).await?;
    assert_eq!(count, 1);

    let hits = rag::search(
        &f.admin_a,
        f.firm_a.id,
        &provider,
        model,
        dims,
        "clausula arbitral",
        SearchFilters::default(),
    )
    .await?;
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].source_type, SOURCE_VAULT_DOCUMENT);
    assert!(hits[0].snippet.contains("Clausula arbitral vigente"));

    // Soft-deleting the Vault document purges its RAG chunks in the same transaction.
    vault::soft_delete(f.admin_a.id, &mut doc).await?;
    let remaining: i64 = db::query!("SELECT COUNT(*) FROM rag_chunks WHERE firm_id = {f.firm_a.id}")
        .scalar()
        .await?
        .unwrap_or(0);
    assert_eq!(remaining, 0);

    // Purging a firm removes all chunks when AI is disabled.
    let case = create!(LegalCase::factory() {
        firm_id: f.firm_a.id,
        title: "Processo ativo",
        description: "Texto para purga por desativação",
    })
    .await?;
    rag::index_legal_case(f.firm_a.id, case.id, &provider, model, dims).await?;
    let purged = rag::purge_firm(f.firm_a.id).await?;
    assert!(purged >= 1);
    let after_purge: i64 = db::query!("SELECT COUNT(*) FROM rag_chunks WHERE firm_id = {f.firm_a.id}")
        .scalar()
        .await?
        .unwrap_or(0);
    assert_eq!(after_purge, 0);

    Ok(())
}

#[laravel::test]
async fn firm_memory_requires_approval_for_agent_proposals_and_scopes_personal_entries(
    app: Application,
) -> laravel::Result<()> {
    let f = setup_fixture(&app).await?;
    let provider = FakeLlmProvider;
    let model = "fake-embedding-v1";
    let dims = DEFAULT_EMBEDDING_DIMENSIONS;
    let now = laravel::now().timestamp();

    // Agent proposal starts as `proposed` and must not be indexed until approved.
    let proposal = create!(FirmMemory {
        firm_id: f.firm_a.id,
        user_id: Some(f.admin_a.id),
        scope: SCOPE_FIRM.to_string(),
        status: STATUS_PROPOSED.to_string(),
        title: "Proposta do agente".to_string(),
        content_encrypted: crypt::encrypt_string("Preferir foro da comarca da Capital.")?,
        proposed_by_agent: Some("Assistente Jurídico".to_string()),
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

    // Personal memory for admin_a is invisible to outsider_a.
    let personal = create!(FirmMemory {
        firm_id: f.firm_a.id,
        user_id: Some(f.admin_a.id),
        scope: SCOPE_PERSONAL.to_string(),
        status: STATUS_APPROVED.to_string(),
        title: "Nota pessoal do sócio".to_string(),
        content_encrypted: crypt::encrypt_string("Estilo conciso nas minutas.")?,
        proposed_by_agent: None::<String>,
        approved_by_id: Some(f.admin_a.id),
        approved_at: Some(now),
        created_at: now,
        updated_at: now,
    })
    .await?;
    assert_eq!(
        rag::index_firm_memory(f.firm_a.id, personal.id, &provider, model, dims).await?,
        1
    );

    let admin_hits = rag::search(
        &f.admin_a,
        f.firm_a.id,
        &provider,
        model,
        dims,
        "estilo conciso",
        SearchFilters::default(),
    )
    .await?;
    assert_eq!(admin_hits.len(), 1);
    assert_eq!(admin_hits[0].source_type, SOURCE_FIRM_MEMORY);

    let outsider_hits = rag::search(
        &f.outsider_a,
        f.firm_a.id,
        &provider,
        model,
        dims,
        "estilo conciso",
        SearchFilters::default(),
    )
    .await?;
    assert!(outsider_hits.is_empty());

    // Approving the proposal via HTTP enables indexing.
    app.post(format!("/erp/juridico/memoria/{}/aprovacao", proposal.id))
        .acting_as(&f.admin_a)
        .await
        .assert_redirect();

    let approved = FirmMemory::find_or_fail(proposal.id).await?;
    assert_eq!(approved.status, STATUS_APPROVED);
    assert_eq!(
        rag::index_firm_memory(f.firm_a.id, proposal.id, &provider, model, dims).await?,
        1
    );

    // Page renders in pt-BR and key rotation succeeds.
    app.get("/erp/juridico/memoria")
        .acting_as(&f.admin_a)
        .await
        .assert_status(200)
        .assert_see("Proposta do agente");

    app.command("sealed:rotate-keys").await.assert_successful();

    Ok(())
}
