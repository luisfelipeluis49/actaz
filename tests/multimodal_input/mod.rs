use app::models::firm::{DEFAULT_WEBSITE_TRANSFER_DESTINATION, WebsiteTransferMechanism};
use app::models::{Firm, User};
use app::services::agents::{
    AgentCompletion, BoxFuture, CompletionRequest, Embedding, EmbeddingRequest, FakeLlmProvider, LlmError, LlmProvider,
    TokenUsage,
};
use laravel::model::update;
use laravel::testing::prelude::*;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Mutex;

mod transcripts;
mod upload;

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

async fn setup_firm_and_admin() -> laravel::Result<(Firm, User)> {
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
