use crate::common::agents::app_with_ai_disabled;
use app::models::firm::{DEFAULT_WEBSITE_TRANSFER_DESTINATION, WebsiteTransferMechanism};
use app::models::firm_memory::STATUS_APPROVED;
use app::models::{Firm, FirmMemory, FirmUser, Profile, User};
use app::services::agents::{
    AgentCompletion, BoxFuture, CompletionRequest, Embedding, EmbeddingRequest, FakeLlmProvider, LlmError, LlmProvider,
};
use laravel::crypt;
use laravel::db;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use std::sync::{Arc, Mutex};

mod memory;
mod rag;

const PREVIOUS_KEY: &str = "test-only-old-key-for-rag-rotate";

fn app_with_ai_enabled() -> Application {
    app::testing::configure()
        .with_env("GEMINI_API_KEY", "test-only-synthetic-key")
        .with_env("GEMINI_PAID_SERVICES", "true")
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

async fn setup_fixture() -> laravel::Result<RagFixture> {
    let mut firm_a = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first()
        .await?
        .expect("seeded firm");
    let admin_a = seeded_user("admin@gammarogoncalves.com.br", "admin_a").await?;
    let outsider_a = seeded_user("autonomo@gammarogoncalves.com.br", "outsider_a").await?;
    let collaborator_a = seeded_user("colaborador@gammarogoncalves.com.br", "collaborator_a").await?;
    let (mut firm_b, admin_b) = seed_other_firm().await?;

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

async fn seeded_user(email: &str, label: &str) -> laravel::Result<User> {
    Ok(User::query().filter(User::email.eq(email)).first().await?.expect(label))
}

async fn seed_other_firm() -> laravel::Result<(Firm, User)> {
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
    Ok((firm_b, admin_b))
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

/// An approved memory owned by `owner_id`; `title`/`content` are encrypted before storing.
async fn seed_approved_memory(
    firm_id: i64,
    owner_id: i64,
    legal_case_id: Option<i64>,
    scope: &str,
    (title, content): (&str, &str),
) -> laravel::Result<FirmMemory> {
    let now = laravel::now().timestamp();
    create!(FirmMemory {
        firm_id: firm_id,
        user_id: Some(owner_id),
        legal_case_id: legal_case_id,
        scope: scope.to_string(),
        status: STATUS_APPROVED.to_string(),
        title_encrypted: crypt::encrypt_string(title)?,
        content_encrypted: crypt::encrypt_string(content)?,
        proposed_by_agent: None::<String>,
        approved_by_id: Some(owner_id),
        approved_at: Some(now),
        created_at: now,
        updated_at: now,
    })
    .await
}

async fn firm_memory_chunk_count(firm_id: i64, source_id: i64) -> laravel::Result<i64> {
    Ok(db::query!(
        "SELECT COUNT(*) FROM rag_chunks WHERE firm_id = {firm_id} AND source_type = 'firm_memory' AND source_id = {source_id}"
    )
    .scalar()
    .await?
    .unwrap_or(0))
}

async fn memory_exists(id: i64) -> laravel::Result<bool> {
    Ok(FirmMemory::query()
        .filter(FirmMemory::id.eq(id))
        .first()
        .await?
        .is_some())
}
