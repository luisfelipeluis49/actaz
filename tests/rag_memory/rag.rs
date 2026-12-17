use super::{RecordingLlmProvider, app_with_ai_disabled, app_with_ai_enabled, setup_fixture};
use app::jobs::IndexRagSource;
use app::models::rag_chunk::SOURCE_LEGAL_CASE;
use app::models::{LegalCase, Publication};
use app::services::agents::DEFAULT_EMBEDDING_DIMENSIONS;
use app::services::rag::{self, SearchFilters};
use app::services::retention;
use app::services::vault::{self, NewDocument};
use laravel::db;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::civil;

#[laravel::test(app = app_with_ai_enabled)]
async fn rag_enforces_tenant_isolation_and_sealed_case_exclusion(_: Application) -> laravel::Result<()> {
    let f = setup_fixture().await?;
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
async fn rag_respects_ai_gate_off_with_zero_embed_requests(_: Application) -> laravel::Result<()> {
    let f = setup_fixture().await?;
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
async fn rag_respects_firm_opt_in_off_with_zero_embed_requests(_: Application) -> laravel::Result<()> {
    let mut f = setup_fixture().await?;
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
    let f = setup_fixture().await?;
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
