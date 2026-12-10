//! Shared helpers for the per-path PII redaction tests (#213, ADR 0075): a capturing provider that records
//! exactly what a real provider would receive, and the synthetic identifiers that must never reach it.
#![allow(dead_code)]

use std::collections::VecDeque;
use std::sync::Mutex;

use app::models::firm::{DEFAULT_WEBSITE_TRANSFER_DESTINATION, WebsiteTransferMechanism};
use app::models::{Firm, User};
use app::services::agents::{
    AgentCompletion, BoxFuture, CompletionRequest, Embedding, EmbeddingRequest, LlmError, LlmProvider,
};
use laravel::model::update;
use laravel::testing::InteractsWithDatabase;

pub const CPF: &str = "526.018.159-06";
pub const CNPJ: &str = "93.786.579/7543-07";
pub const CNJ: &str = "1017865-10.2023.8.26.0100";
pub const OAB: &str = "OAB/SP 123.456";
pub const EMAIL: &str = "joao.silva@exemplo.com.br";
pub const PHONE: &str = "(11) 99987-6543";
pub const ALL: [&str; 6] = [CPF, CNPJ, CNJ, OAB, EMAIL, PHONE];

/// One sentence carrying every identifier kind.
pub fn sentence() -> String {
    format!("CPF {CPF}, CNPJ {CNPJ}, processo {CNJ}, {OAB}, e-mail {EMAIL}, fone {PHONE}")
}

pub fn completion(content: &str) -> AgentCompletion {
    AgentCompletion {
        content: content.to_string(),
        provider: "fake".to_string(),
        model: "fake-balanced-v1".to_string(),
        tool_calls: Vec::new(),
        citations: Vec::new(),
        finish_reason: Some("completed".to_string()),
        usage: None,
        request_id: Some("req-pii".to_string()),
        continuation: None,
    }
}

/// Records every request; replies from a script, then with `{"ok":true}`-style default text.
#[derive(Default)]
pub struct Capture {
    requests: Mutex<Vec<CompletionRequest>>,
    embeds: Mutex<Vec<String>>,
    script: Mutex<VecDeque<AgentCompletion>>,
}

impl Capture {
    pub fn scripted(script: impl IntoIterator<Item = AgentCompletion>) -> Self {
        Self {
            script: Mutex::new(script.into_iter().collect()),
            ..Self::default()
        }
    }

    pub fn requests(&self) -> Vec<CompletionRequest> {
        self.requests.lock().unwrap().clone()
    }

    pub fn embeds(&self) -> Vec<String> {
        self.embeds.lock().unwrap().clone()
    }

    /// Everything sent to the provider so far, as one string to grep.
    pub fn everything_sent(&self) -> String {
        let turns: Vec<_> = self.requests().into_iter().map(|request| request.turns).collect();
        format!(
            "{}\n{}",
            serde_json::to_string(&turns).unwrap(),
            self.embeds().join("\n")
        )
    }

    pub fn assert_clean(&self) {
        let sent = self.everything_sent();
        for value in ALL {
            assert!(!sent.contains(value), "{value} reached the provider");
        }
    }
}

impl LlmProvider for Capture {
    fn complete<'a>(&'a self, request: &'a CompletionRequest) -> BoxFuture<'a, Result<AgentCompletion, LlmError>> {
        self.requests.lock().unwrap().push(request.clone());
        let next = self.script.lock().unwrap().pop_front();
        Box::pin(async move { Ok(next.unwrap_or_else(|| completion(r#"{"ok":true}"#))) })
    }

    fn embed<'a>(&'a self, request: &'a EmbeddingRequest) -> BoxFuture<'a, Result<Embedding, LlmError>> {
        self.embeds.lock().unwrap().push(request.text.clone());
        let values = vec![0.25; usize::from(request.output_dimensions)];
        Box::pin(async move {
            Ok(Embedding {
                model: "fake-embedding-v1".to_string(),
                values,
            })
        })
    }
}

/// Turns on ERP AI for the firm (transfer mechanism, opt-in, confirmation) so AI paths run.
pub async fn enable_erp_ai(firm: &mut Firm, admin: &User) -> laravel::Result<()> {
    let mut identity = firm.public_site_identity.clone().unwrap_or_default();
    identity.transfer_mechanism = Some(WebsiteTransferMechanism::AnpdStandardContractualClauses);
    identity.transfer_destination_countries = Some(DEFAULT_WEBSITE_TRANSFER_DESTINATION.to_string());
    identity.erp_ai_enabled = true;
    identity.erp_ai_confirmed_on = Some("2026-12-05".to_string());
    identity.erp_ai_confirmed_by = Some(admin.id);
    identity.erp_ai_auto_run_read_only = true;
    update!(firm {
        public_site_identity: Some(identity)
    })
    .await?;
    Ok(())
}

/// The seeded firm and its administrator.
pub async fn seeded_firm_and_admin(app: &laravel::Application) -> laravel::Result<(Firm, User)> {
    app.seed(app::seeders::database).await;
    let mut firm = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first()
        .await?
        .expect("seeded firm");
    let admin = User::query()
        .filter(User::email.eq("admin@gammarogoncalves.com.br"))
        .first()
        .await?
        .expect("seeded admin");
    enable_erp_ai(&mut firm, &admin).await?;
    Ok((firm, admin))
}
