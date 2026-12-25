//! Publication sources (ADR 0013, `docs/domain/publications.md`).
//!
//! A source answers targeted queries, by (OAB number, state) or by CNJ number, with items normalised into
//! [`RawPublication`]. Matching, storage and deadlines live elsewhere; sources never touch the database.

pub mod caderno;
pub mod djen;
pub mod fake;
pub mod freshness;
pub mod import;
pub mod inbox;
pub mod moved_deadlines;
pub mod rate_limiter;
pub mod reconciliation;
pub mod reopening;
pub mod watchlist;

use std::fmt;

use laravel::time::civil::Date;
use sha2::{Digest, Sha256};

use crate::services::agents::BoxFuture;

pub use djen::DjenPublicationSource;
pub use fake::FakePublicationSource;

/// One targeted query over an availability-date range (inclusive).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SourceQuery {
    /// `number` is normalised ([`crate::support::oab::normalize_number`]); `state` is one of the 27 sections.
    ByOab {
        number: String,
        state: String,
        from: Date,
        to: Date,
    },
    /// `digits` are the 20 digits of the CNJ number.
    ByCaseNumber { digits: String, from: Date, to: Date },
    /// Party name filter (`nomeParte`, min 5 chars, #217).
    ByPartyName { name: String, from: Date, to: Date },
    /// Full-text custom term search (`texto`, min 5 chars, #217).
    ByCustomTerm { term: String, from: Date, to: Date },
}

impl SourceQuery {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::ByOab { .. } => "oab",
            Self::ByCaseNumber { .. } => "case_number",
            Self::ByPartyName { .. } => "party_name",
            Self::ByCustomTerm { .. } => "custom_term",
        }
    }

    pub fn range(&self) -> (Date, Date) {
        match self {
            Self::ByOab { from, to, .. }
            | Self::ByCaseNumber { from, to, .. }
            | Self::ByPartyName { from, to, .. }
            | Self::ByCustomTerm { from, to, .. } => (*from, *to),
        }
    }

    /// Identifies the query in audit rows without storing the full OAB, CNJ number, party name or custom term.
    pub fn redacted_key(&self) -> String {
        match self {
            Self::ByOab { number, state, .. } => format!("{state}/…{}", tail(number, 2)),
            Self::ByCaseNumber { digits, .. } => {
                let court = digits.get(13..16).map(|jtr| format!("{}.{}", &jtr[..1], &jtr[1..]));
                format!("{}/…{}", court.unwrap_or_default(), tail(digits, 4))
            }
            Self::ByPartyName { name, .. } => format!("party:{}", short_digest(name)),
            Self::ByCustomTerm { term, .. } => format!("term:{}", short_digest(term)),
        }
    }
}

fn short_digest(value: &str) -> String {
    let normalized = value.trim().to_lowercase();
    let digest = Sha256::digest(normalized.as_bytes());
    digest.iter().take(4).map(|b| format!("{b:02x}")).collect()
}

fn tail(value: &str, n: usize) -> &str {
    &value[value.len().saturating_sub(n)..]
}

/// A lawyer listed as a recipient of a communication.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecipientLawyer {
    pub name: String,
    /// Normalised OAB number, when readable.
    pub number: Option<String>,
    /// Normalised OAB section, when valid.
    pub state: Option<String>,
}

/// A source item, normalised. `payload` keeps the item verbatim.
#[derive(Clone, Debug)]
pub struct RawPublication {
    pub source_id: String,
    pub source_hash: Option<String>,
    pub source_url: Option<String>,
    pub tribunal: String,
    pub court_unit: Option<String>,
    pub court_unit_source_id: Option<String>,
    /// CNJ number in the Res. CNJ 65/2008 mask, when the source gave 20 digits.
    pub case_number: Option<String>,
    pub communication_type: Option<String>,
    pub document_type: Option<String>,
    pub procedural_class: Option<String>,
    pub medium: Option<String>,
    pub availability_date: Date,
    /// Tribunal-supplied HTML, verbatim.
    pub text: String,
    pub active: bool,
    pub cancelled_on: Option<Date>,
    pub cancellation_reason: Option<String>,
    pub lawyers: Vec<RecipientLawyer>,
    pub party_names: Vec<String>,
    /// SHA-256 of the content fields only, so bookkeeping fields such as `updated_at` never create revisions.
    pub content_sha256: String,
    pub payload: serde_json::Value,
}

impl RawPublication {
    pub fn is_cancelled(&self) -> bool {
        !self.active || self.cancelled_on.is_some() || self.cancellation_reason.is_some()
    }

    /// The 20 CNJ digits, for matching.
    pub fn case_digits(&self) -> Option<String> {
        self.case_number
            .as_deref()
            .map(|n| n.chars().filter(char::is_ascii_digit).collect())
    }
}

/// The items returned for one query, with what the audit row needs.
#[derive(Debug, Default)]
pub struct Fetched {
    pub items: Vec<RawPublication>,
    pub http_status: Option<u16>,
    pub requests: u32,
}

/// A failed fetch. Deliberately holds no URL and no response body: both can carry OAB numbers, CNJ numbers and
/// publication text, which must never reach logs or error reports (LGPD; AGENTS.md rule 3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceError {
    pub query_kind: &'static str,
    pub http_status: Option<u16>,
    pub reason: &'static str,
}

impl fmt::Display for SourceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.http_status {
            Some(status) => write!(f, "{} query failed: {} (HTTP {status})", self.query_kind, self.reason),
            None => write!(f, "{} query failed: {}", self.query_kind, self.reason),
        }
    }
}

impl std::error::Error for SourceError {}

pub trait PublicationSource: Send + Sync {
    /// Value stored in `publications.source`.
    fn key(&self) -> &'static str;

    fn fetch<'a>(&'a self, query: &'a SourceQuery) -> BoxFuture<'a, Result<Fetched, SourceError>>;
}

/// Tribunal HTML as plain text for display. The UI never renders source HTML.
pub fn html_to_text(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut chars = html.chars().peekable();

    while let Some(c) = chars.next() {
        if c == '<' {
            push_tag_break(&mut out, &mut chars);
        } else if c == '&' {
            push_entity(&mut out, &mut chars);
        } else {
            out.push(c);
        }
    }

    collapse_blank_lines(&out)
}

/// Skips a tag, emitting a line break for block-level tags.
fn push_tag_break(out: &mut String, chars: &mut std::iter::Peekable<std::str::Chars<'_>>) {
    let mut tag = String::new();
    for t in chars.by_ref() {
        if t == '>' {
            break;
        }
        tag.push(t);
    }
    let name: String = tag
        .trim_start_matches('/')
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_ascii_lowercase();
    if matches!(
        name.as_str(),
        "br" | "p" | "div" | "li" | "tr" | "h1" | "h2" | "h3" | "h4"
    ) {
        out.push('\n');
    }
}

/// Decodes an entity (`&amp;`, `&#65;`, ...); an unterminated or unknown one is kept verbatim.
fn push_entity(out: &mut String, chars: &mut std::iter::Peekable<std::str::Chars<'_>>) {
    let mut entity = String::new();
    while let Some(&next) = chars.peek() {
        if next == ';' || entity.len() > 8 {
            break;
        }
        entity.push(next);
        chars.next();
    }
    if chars.peek() == Some(&';') {
        chars.next();
        out.push_str(&decode_entity(&entity).unwrap_or_else(|| format!("&{entity};")));
    } else {
        out.push('&');
        out.push_str(&entity);
    }
}

/// Trims each line's whitespace, keeps at most one blank line in a row, and drops leading blank lines.
fn collapse_blank_lines(out: &str) -> String {
    let lines: Vec<String> = out
        .lines()
        .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect();
    let mut text = String::new();
    let mut blank = 0;
    for line in lines {
        if line.is_empty() {
            blank += 1;
            if blank > 1 || text.is_empty() {
                continue;
            }
        } else {
            blank = 0;
        }
        text.push_str(&line);
        text.push('\n');
    }

    text.trim().to_string()
}

fn decode_entity(entity: &str) -> Option<String> {
    let named = match entity {
        "amp" => "&",
        "lt" => "<",
        "gt" => ">",
        "quot" => "\"",
        "apos" | "#39" => "'",
        "nbsp" => " ",
        "ordm" => "º",
        "ordf" => "ª",
        "sect" => "§",
        "ccedil" => "ç",
        "atilde" => "ã",
        "otilde" => "õ",
        "aacute" => "á",
        "eacute" => "é",
        "iacute" => "í",
        "oacute" => "ó",
        "uacute" => "ú",
        "acirc" => "â",
        "ecirc" => "ê",
        "ocirc" => "ô",
        "agrave" => "à",
        _ => {
            let code = entity.strip_prefix('#')?;
            let value = match code.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => code.parse().ok()?,
            };
            return char::from_u32(value).map(String::from);
        }
    };

    Some(named.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_tags_and_decodes_entities() {
        let html = "<p>Intima&ccedil;&atilde;o</p><p>Prazo de 15 dias &amp; art. 219<br>CPC</p><script>x</script>";
        assert_eq!(html_to_text(html), "Intimação\n\nPrazo de 15 dias & art. 219\nCPC\nx");
    }

    #[test]
    fn keeps_unknown_entities_and_bare_ampersands() {
        assert_eq!(html_to_text("A & B &foo; &#233;"), "A & B &foo; é");
    }

    #[test]
    fn redacts_query_keys() {
        let date = laravel::time::civil::date(2026, 12, 1);
        let oab = SourceQuery::ByOab {
            number: "999001".into(),
            state: "SP".into(),
            from: date,
            to: date,
        };
        assert_eq!(oab.redacted_key(), "SP/…01");

        let cnj = SourceQuery::ByCaseNumber {
            digits: "10001233520248260100".into(),
            from: date,
            to: date,
        };
        assert_eq!(cnj.redacted_key(), "8.26/…0100");

        let party = SourceQuery::ByPartyName {
            name: "Maria Clara de Oliveira".into(),
            from: date,
            to: date,
        };
        assert!(party.redacted_key().starts_with("party:"));
        assert_eq!(party.redacted_key().len(), "party:".len() + 8);
        assert!(!party.redacted_key().to_lowercase().contains("maria"));

        let term = SourceQuery::ByCustomTerm {
            term: "Falência Acme Ltda".into(),
            from: date,
            to: date,
        };
        assert!(term.redacted_key().starts_with("term:"));
        assert_eq!(term.redacted_key().len(), "term:".len() + 8);
        assert!(!term.redacted_key().to_lowercase().contains("acme"));
    }
}
