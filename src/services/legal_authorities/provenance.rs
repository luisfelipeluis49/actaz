//! Strict provenance validation and official HTTPS host allowlist (#215, ADR 0080).

use laravel::time::{Timestamp, civil::Date};
use sha2::{Digest, Sha256};

use crate::models::{COURTS, KINDS, VALIDITY_STATUSES};

use super::{AuthorityError, AuthorityImportRecord};

pub const STF_HOSTS: [&str; 3] = ["portal.stf.jus.br", "jurisprudencia.stf.jus.br", "www.stf.jus.br"];

pub const STJ_HOSTS: [&str; 3] = ["scon.stj.jus.br", "processo.stj.jus.br", "www.stj.jus.br"];

pub const OFFICIAL_HOSTS: [&str; 6] = [
    "portal.stf.jus.br",
    "jurisprudencia.stf.jus.br",
    "www.stf.jus.br",
    "scon.stj.jus.br",
    "processo.stj.jus.br",
    "www.stj.jus.br",
];

#[derive(Clone, Debug)]
pub struct ValidatedAuthority {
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
    pub text_sha256: String,
}

/// Canonicalizes `enunciado` text (CRLF/CR -> LF and trims outer whitespace).
pub fn normalize_enunciado(raw: &str) -> String {
    raw.replace("\r\n", "\n").replace('\r', "\n").trim().to_string()
}

/// Computes lowercase hex SHA-256 of the canonicalized `enunciado`.
pub fn compute_text_sha256(enunciado: &str) -> String {
    let canonical = normalize_enunciado(enunciado);
    let digest = Sha256::digest(canonical.as_bytes());
    hex::encode(digest)
}

/// Validates that `raw` is a clean HTTPS URL pointing strictly to an allowlisted STF/STJ host.
pub fn validate_official_source_url(raw: &str) -> Result<String, AuthorityError> {
    validate_url_against_hosts(raw, &OFFICIAL_HOSTS)
}

/// Validates that `raw` is a clean HTTPS URL pointing strictly to an official host of `court`.
pub fn validate_official_source_url_for_court(raw: &str, court: &str) -> Result<String, AuthorityError> {
    let allowed: &[&str] = match court {
        "STF" => &STF_HOSTS,
        "STJ" => &STJ_HOSTS,
        _ => &[],
    };
    validate_url_against_hosts(raw, allowed)
}

fn validate_url_against_hosts(raw: &str, allowed_hosts: &[&str]) -> Result<String, AuthorityError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(AuthorityError::UntrustedSourceUrl(trimmed.to_string()));
    }
    let Some(rest) = trimmed.strip_prefix("https://") else {
        return Err(AuthorityError::UntrustedSourceUrl(trimmed.to_string()));
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') || authority.contains('[') {
        return Err(AuthorityError::UntrustedSourceUrl(trimmed.to_string()));
    }
    let host = extract_official_host(authority, trimmed)?;
    if !allowed_hosts.contains(&host.as_str()) {
        return Err(AuthorityError::UntrustedSourceUrl(trimmed.to_string()));
    }
    Ok(trimmed.to_string())
}

fn extract_official_host(authority: &str, full_url: &str) -> Result<String, AuthorityError> {
    match authority.split_once(':') {
        None => Ok(authority.to_ascii_lowercase()),
        Some((host, "443")) if !host.is_empty() => Ok(host.to_ascii_lowercase()),
        Some(_) => Err(AuthorityError::UntrustedSourceUrl(full_url.to_string())),
    }
}

fn require_non_empty(value: &str, field: &'static str, max_chars: usize) -> Result<String, AuthorityError> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(AuthorityError::InvalidField(field, "não pode ser vazio"));
    }
    if trimmed.chars().count() > max_chars {
        return Err(AuthorityError::InvalidField(field, "excede o tamanho máximo permitido"));
    }
    Ok(trimmed.to_string())
}

/// Validates all provenance invariants before persisting a legal authority record.
pub fn validate_authority_input(rec: &AuthorityImportRecord) -> Result<ValidatedAuthority, AuthorityError> {
    let court = rec.court.trim().to_ascii_uppercase();
    if !COURTS.contains(&court.as_str()) {
        return Err(AuthorityError::InvalidField("court", "deve ser STF ou STJ"));
    }
    let kind = rec.kind.trim().to_ascii_lowercase();
    if !KINDS.contains(&kind.as_str()) {
        return Err(AuthorityError::InvalidField("kind", "tipo de autoridade inválido"));
    }
    let validity_status = rec.validity_status.trim().to_ascii_lowercase();
    if !VALIDITY_STATUSES.contains(&validity_status.as_str()) {
        return Err(AuthorityError::InvalidField(
            "validity_status",
            "status de vigência inválido",
        ));
    }
    if validity_status == "vigente" && rec.validity_checked_at.is_none() {
        return Err(AuthorityError::UnverifiedVigente);
    }
    build_validated_authority(rec, court, kind, validity_status)
}

fn build_validated_authority(
    rec: &AuthorityImportRecord,
    court: String,
    kind: String,
    validity_status: String,
) -> Result<ValidatedAuthority, AuthorityError> {
    let identifier = require_non_empty(&rec.identifier, "identifier", 120)?;
    let title = require_non_empty(&rec.title, "title", 300)?;
    let edition = require_non_empty(&rec.edition, "edition", 120)?;
    let enunciado = normalize_enunciado(&rec.enunciado);
    if enunciado.is_empty() {
        return Err(AuthorityError::InvalidField("enunciado", "não pode ser vazio"));
    }
    let source_url = validate_official_source_url_for_court(&rec.source_url, &court)?;
    let text_sha256 = verify_or_compute_sha256(&enunciado, rec.text_sha256.as_deref())?;

    Ok(ValidatedAuthority {
        court,
        kind,
        identifier,
        title,
        enunciado,
        source_url,
        edition,
        published_on: rec.published_on,
        validity_status,
        validity_checked_at: rec.validity_checked_at,
        retrieved_at: rec.retrieved_at,
        text_sha256,
    })
}

fn verify_or_compute_sha256(canonical_enunciado: &str, provided: Option<&str>) -> Result<String, AuthorityError> {
    let computed = compute_text_sha256(canonical_enunciado);
    if let Some(expected) = provided.map(str::trim).filter(|s| !s.is_empty())
        && !expected.eq_ignore_ascii_case(&computed)
    {
        return Err(AuthorityError::HashMismatch {
            expected: expected.to_string(),
            computed,
        });
    }
    Ok(computed)
}
