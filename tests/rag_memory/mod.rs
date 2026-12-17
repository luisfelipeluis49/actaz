use app::models::firm::{DEFAULT_WEBSITE_TRANSFER_DESTINATION, WebsiteTransferMechanism};
use app::models::{Firm, FirmUser, Profile, User};
use app::services::agents::{
    AgentCompletion, BoxFuture, CompletionRequest, Embedding, EmbeddingRequest, FakeLlmProvider, LlmError, LlmProvider,
};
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

async fn setup_fixture() -> laravel::Result<RagFixture> {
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
