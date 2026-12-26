//! Public data extraction and monitoring (#70, ADR 0073): court movements (andamentos) of the firm's own cases,
//! fetched from a commercial aggregator behind [`ProcessDataSource`].
//!
//! Hard rules (spike 0007): no DataJud adapter (its terms forbid commercial use) and no court-site scraping. The
//! provider is asked about a CNJ number and nothing else ([`MovementQuery`] carries no party, title or case data). Sealed
//! cases are skipped unless an Administrator explicitly opts the case in (#204, ADR 0073 amendment). Movements never create deadlines: a human triages them (AGENTS.md §5.5, §5.6).
//! Nothing here reaches an LLM, and movement text never appears in notifications, logs or errors.

pub mod fake;
pub mod judit;
pub mod rate_limiter;
pub mod store;
pub mod sweep;

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use crate::config::services::ProcessMonitoring as ProcessMonitoringConfig;
use crate::support::cnj::CnjNumber;

pub use fake::{FakeProcessDataSource, NoNetworkProcessDataSource};
pub use judit::JuditProcessDataSource;
pub use rate_limiter::ProviderLimiter;
pub use store::*;
pub use sweep::{SweepReport, sweep};

pub const SUBJECT_TYPE: &str = "ProcessMonitor";
pub const MOVEMENT_SUBJECT_TYPE: &str = "ProcessMovement";
pub const NOTIFICATION_KIND: &str = "processo.andamento";

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// The only thing a provider is ever told about a case: the 20 CNJ digits and the court code derived from them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MovementQuery {
    pub cnj_digits: String,
    /// The `J.TR` fields of the CNJ number, e.g. `8.26` (TJSP).
    pub tribunal: String,
}

/// One movement as the provider reports it. `source_movement_id` is the provider's own stable id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawMovement {
    pub source_movement_id: String,
    pub occurred_unix: i64,
    pub code: Option<String>,
    pub description: String,
}

/// A failed fetch. Holds a fixed reason code only: no URL, no body and no CNJ number ever end up in logs, in
/// `process_monitors.last_error` or on the page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceError {
    pub http_status: Option<u16>,
    pub reason: &'static str,
}

pub const REASON_RATE_LIMITED: &str = "rate_limited";
pub const REASON_UNAUTHORIZED: &str = "unauthorized";
pub const REASON_UNAVAILABLE: &str = "unavailable";
pub const REASON_BAD_RESPONSE: &str = "bad_response";
pub const REASON_PENDING: &str = "pending";
pub const REASON_INVALID_CNJ: &str = "invalid_cnj";
/// No key opens the stored number (#519). Switching the monitor on again takes the number from the case.
pub const REASON_UNREADABLE_CNJ: &str = "unreadable_cnj";

impl SourceError {
    pub fn is_rate_limited(&self) -> bool {
        self.reason == REASON_RATE_LIMITED
    }
}

impl std::fmt::Display for SourceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "process source failed: {}", self.reason)
    }
}

impl std::error::Error for SourceError {}

/// pt-BR text for a stored error code (the translation layer for the pages).
pub fn error_label(code: &str) -> &'static str {
    match code {
        REASON_RATE_LIMITED => "Limite de consultas do provedor atingido; a verificação será refeita no próximo ciclo.",
        REASON_UNAUTHORIZED => "O provedor recusou a chave de acesso.",
        REASON_UNAVAILABLE => "O provedor não respondeu.",
        REASON_BAD_RESPONSE => "Resposta inesperada do provedor.",
        REASON_PENDING => "O provedor ainda está processando a consulta.",
        REASON_INVALID_CNJ => "O número CNJ do processo é inválido.",
        REASON_UNREADABLE_CNJ => {
            "O número CNJ guardado está ilegível, e o processo não é consultado. Desative e ative o monitoramento de novo."
        }
        _ => "Falha na última verificação.",
    }
}

/// Provider abstraction. Dyn-compatible: handlers and the job hold `Arc<dyn ProcessDataSource>`.
pub trait ProcessDataSource: Send + Sync {
    /// Value stored in `process_monitors.provider` and `process_movements.source`.
    fn key(&self) -> &'static str;

    fn fetch<'a>(&'a self, query: &'a MovementQuery) -> BoxFuture<'a, Result<Vec<RawMovement>, SourceError>>;
}

/// Container-bound override for tests (`FakeProcessDataSource`). Without it the configured aggregator is used, or
/// nothing when no key is set, in which case the pages say "monitoramento não configurado".
#[derive(Clone, Default)]
pub struct ProcessSourceOverride(pub Option<Arc<dyn ProcessDataSource>>);

/// Picks the data source. `None` means the feature is disabled.
pub fn resolve_source(
    over: &ProcessSourceOverride,
    config: &ProcessMonitoringConfig,
) -> laravel::Result<Option<Arc<dyn ProcessDataSource>>> {
    if let Some(source) = over.0.clone() {
        return Ok(Some(source));
    }
    if !config.is_configured() {
        return Ok(None);
    }
    let key = config.judit_api_key.as_deref().unwrap_or_default();
    Ok(Some(Arc::new(JuditProcessDataSource::new(
        &config.judit_base_url,
        key,
    )?)))
}

/// The provider query for a CNJ number: the digits and the `J.TR` court code, nothing else.
pub fn query_for(number: &CnjNumber) -> MovementQuery {
    let masked = number.to_string();
    let tribunal = masked.split('.').collect::<Vec<_>>();
    MovementQuery {
        cnj_digits: masked.chars().filter(char::is_ascii_digit).collect(),
        tribunal: format!(
            "{}.{}",
            tribunal.get(2).copied().unwrap_or_default(),
            tribunal.get(3).copied().unwrap_or_default()
        ),
    }
}

/// The answer for one wrong form field. It reads and changes nothing.
pub fn invalid(field: &str, message: &str) -> laravel::Error {
    let mut errors = laravel::validation::InvalidInput::new();
    errors.add(field, message);
    errors.into()
}

pub(crate) fn conflict(message: &'static str) -> laravel::Error {
    laravel::abort_with(409, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_carries_only_digits_and_court() {
        let number = CnjNumber::parse("1000123-35.2024.8.26.0100").expect("valid CNJ");
        let query = query_for(&number);
        assert_eq!(query.cnj_digits, "10001233520248260100");
        assert_eq!(query.tribunal, "8.26");
    }

    #[test]
    fn error_codes_have_pt_br_labels() {
        assert!(error_label(REASON_RATE_LIMITED).contains("Limite"));
        assert!(error_label("something_else").contains("Falha"));
    }
}
