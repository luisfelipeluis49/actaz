//! Official STF/STJ legal-authority corpus service (#215, ADR 0080).
//!
//! Global, firm-agnostic reference data containing only public Brazilian superior-court
//! enunciados from allowlisted official STF/STJ HTTPS domains.

use std::future::Future;
use std::pin::Pin;

use laravel::time::{Timestamp, civil::Date};
use serde::{Deserialize, Serialize};
use thiserror::Error;

pub mod curated;
pub mod provenance;
pub mod search;
pub mod source;
pub mod sync;

pub use provenance::{
    OFFICIAL_HOSTS, STF_HOSTS, STJ_HOSTS, ValidatedAuthority, compute_text_sha256, normalize_enunciado,
    validate_authority_input, validate_official_source_url, validate_official_source_url_for_court,
};
pub use search::{AuthoritySearchFilters, AuthoritySearchHit, MAX_QUERY_CHARS, browse_authorities, search_authorities};
pub use source::{MAX_RESPONSE_BYTES, OfficialHttpAuthoritySource, fetch_records_from_url};
pub use sync::{SyncReport, sync_from_records, sync_from_source};

pub type SourceFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Input record produced by an official authority source or offline fixture.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AuthorityImportRecord {
    pub court: String,
    pub kind: String,
    pub identifier: String,
    pub title: String,
    pub enunciado: String,
    pub source_url: String,
    pub edition: String,
    pub published_on: Date,
    pub validity_status: String,
    pub validity_checked_at: Option<Timestamp>,
    pub retrieved_at: Timestamp,
    #[serde(default)]
    pub text_sha256: Option<String>,
}

#[derive(Debug, Error)]
pub enum AuthorityError {
    #[error("campo inválido ({0}): {1}")]
    InvalidField(&'static str, &'static str),
    #[error("URL de origem não pertence a domínio oficial STF/STJ HTTPS: {0}")]
    UntrustedSourceUrl(String),
    #[error("redirecionamento bloqueado ao consultar fonte oficial: {0}")]
    RedirectBlocked(String),
    #[error("hash SHA-256 divergente (esperado {expected}, calculado {computed})")]
    HashMismatch { expected: String, computed: String },
    #[error("status 'vigente' exige validity_checked_at preenchido")]
    UnverifiedVigente,
    #[error("sincronização de autoridades jurídicas desabilitada (LEGAL_AUTHORITIES_SYNC_ENABLED=false)")]
    SyncDisabled,
    #[error("erro ao consultar fonte oficial: {0}")]
    Network(String),
    #[error("erro de banco de dados: {0}")]
    Database(String),
}

impl From<laravel::Error> for AuthorityError {
    fn from(err: laravel::Error) -> Self {
        Self::Database(err.to_string())
    }
}

/// Pluggable source of official STF/STJ authority records.
pub trait LegalAuthoritySource: Send + Sync {
    fn fetch(&self) -> SourceFuture<'_, Result<Vec<AuthorityImportRecord>, AuthorityError>>;
}

/// Deterministic, offline in-memory source for tests and curated baseline fixtures.
#[derive(Clone, Debug, Default)]
pub struct FixtureAuthoritySource {
    records: Vec<AuthorityImportRecord>,
}

impl FixtureAuthoritySource {
    pub fn new(records: Vec<AuthorityImportRecord>) -> Self {
        Self { records }
    }

    pub fn curated() -> Self {
        Self {
            records: curated::curated_authorities(),
        }
    }
}

impl LegalAuthoritySource for FixtureAuthoritySource {
    fn fetch(&self) -> SourceFuture<'_, Result<Vec<AuthorityImportRecord>, AuthorityError>> {
        let records = self.records.clone();
        Box::pin(async move { Ok(records) })
    }
}
