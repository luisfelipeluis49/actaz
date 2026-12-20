//! Versioned Brazilian federal legislation corpus service (#216, ADR 0081).
//!
//! Imports exclusively from official federal HTTPS sources (Planalto, LexML, Normas.leg.br),
//! validates text quality (rejecting OCR/mojibake artifacts), tracks article amendments and
//! revocations in append-only `federal_norm_revisions`, and serves PII-free lookup queries.

use std::fmt;
use std::future::Future;
use std::pin::Pin;

use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

pub mod curated;
pub mod lookup;
pub mod provenance;
pub mod quality;
pub mod source;
pub mod sync;

pub use curated::curated_federal_norms;
pub use lookup::{
    MAX_QUERY_CHARS, NormSearchFilters, NormSearchHit, ReadArticleHit, ReadArticleOutcome, ReadArticleRequest,
    browse_norms, contains_client_pii, read_article, search_norms,
};
pub use provenance::{
    OFFICIAL_LEGISLATION_HOSTS, ValidatedArticle, ValidatedNorm, compute_sha256, normalize_article_key, normalize_text,
    validate_norm_import, validate_official_legislation_url,
};
pub use quality::{TextQualityIssue, validate_article_text_quality, validate_text_quality};
pub use source::{
    MAX_RESPONSE_BYTES, OfficialHttpLegislationSource, fetch_norms_from_loopback_for_test, fetch_norms_from_url,
};
pub use sync::{SyncReport, sync_from_records, sync_from_source};

pub type SourceFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ArticleAlinea {
    pub letter: String,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub redacao_dada_por: Option<String>,
    #[serde(default)]
    pub revoked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revoked_by: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ArticleInciso {
    pub number: String,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub redacao_dada_por: Option<String>,
    #[serde(default)]
    pub revoked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revoked_by: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub alineas: Vec<ArticleAlinea>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ArticleParagraph {
    pub number: String,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub redacao_dada_por: Option<String>,
    #[serde(default)]
    pub revoked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revoked_by: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub incisos: Vec<ArticleInciso>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ArticleImportRecord {
    pub article_key: String,
    pub article_label: String,
    pub caput: String,
    #[serde(default)]
    pub paragraphs: Vec<ArticleParagraph>,
    #[serde(default)]
    pub incisos: Vec<ArticleInciso>,
    pub full_text: String,
    #[serde(default)]
    pub revoked: bool,
    #[serde(default)]
    pub revoked_by: Option<String>,
    #[serde(default)]
    pub redacao_dada_por: Option<String>,
    pub source_url: String,
    #[serde(default)]
    pub content_sha256: Option<String>,
    pub fetched_at: Timestamp,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NormImportRecord {
    pub urn: String,
    pub norm_type: String,
    pub code: String,
    pub number: String,
    pub year: i32,
    pub title: String,
    pub ementa: String,
    pub source_url: String,
    #[serde(default)]
    pub content_sha256: Option<String>,
    pub validity_status: String,
    pub validity_checked_at: Option<Timestamp>,
    pub fetched_at: Timestamp,
    #[serde(default)]
    pub articles: Vec<ArticleImportRecord>,
}

#[derive(Debug)]
pub enum LegislationError {
    UntrustedSourceUrl(String),
    InvalidField(&'static str, &'static str),
    UnverifiedVigente,
    HashMismatch { expected: String, computed: String },
    TextQuality(TextQualityIssue),
    PiiInQuery,
    QueryTooLong(usize),
    SyncDisabled,
    RedirectBlocked(String),
    Network(String),
    Database(String),
}

impl fmt::Display for LegislationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UntrustedSourceUrl(url) => write!(f, "URL de origem não oficial ou inválida: {url}"),
            Self::InvalidField(field, msg) => write!(f, "Campo '{field}' inválido: {msg}"),
            Self::UnverifiedVigente => {
                write!(f, "Norma com status 'vigente' exige validity_checked_at preenchido")
            }
            Self::HashMismatch { expected, computed } => {
                write!(f, "Divergência de SHA-256: esperado {expected}, calculado {computed}")
            }
            Self::TextQuality(issue) => write!(f, "Falha de qualidade textual: {issue}"),
            Self::PiiInQuery => write!(
                f,
                "A consulta de legislação deve conter apenas nomes ou números de normas, nunca dados pessoais ou números de processo."
            ),
            Self::QueryTooLong(max) => write!(f, "A consulta excede o limite de {max} caracteres."),
            Self::SyncDisabled => write!(f, "Sincronização da legislação federal desabilitada."),
            Self::RedirectBlocked(url) => write!(f, "Redirecionamento HTTP bloqueado para URL oficial: {url}"),
            Self::Network(msg) => write!(f, "Falha de rede na consulta à fonte oficial: {msg}"),
            Self::Database(msg) => write!(f, "Erro de banco de dados na legislação federal: {msg}"),
        }
    }
}

impl std::error::Error for LegislationError {}

impl From<laravel::Error> for LegislationError {
    fn from(err: laravel::Error) -> Self {
        Self::Database(err.to_string())
    }
}

/// Source abstraction for loading federal legislation records without coupling sync logic to HTTP.
pub trait FederalLegislationSource: Send + Sync {
    fn fetch(&self) -> SourceFuture<'_, Result<Vec<NormImportRecord>, LegislationError>>;
}

/// Offline in-memory source used by tests and curated seed fixtures (zero network calls).
#[derive(Clone, Debug)]
pub struct FixtureLegislationSource {
    records: Vec<NormImportRecord>,
}

impl FixtureLegislationSource {
    pub fn new(records: Vec<NormImportRecord>) -> Self {
        Self { records }
    }

    pub fn curated() -> Self {
        Self::new(curated_federal_norms())
    }
}

impl FederalLegislationSource for FixtureLegislationSource {
    fn fetch(&self) -> SourceFuture<'_, Result<Vec<NormImportRecord>, LegislationError>> {
        let records = self.records.clone();
        Box::pin(async move { Ok(records) })
    }
}
