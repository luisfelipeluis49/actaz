//! DJEN (Diário de Justiça Eletrônico Nacional) connector over the public Comunica API
//! (`GET /api/v1/comunicacao`, OpenAPI `djen.yml` v1.0.4; spike 0007 §1.2).
//!
//! On by default (`DJEN_IMPORT_ENABLED`, #107) under #81 round 2 F1: only targeted queries by OAB pair and CNJ number,
//! every request through the process-wide limiter (`rate_limiter::DJEN_LIMITER`).

use std::sync::Arc;

use laravel::http::client;
use laravel::prelude::*;
use laravel::time::civil::Date;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::rate_limiter::{DJEN_LIMITER, RateLimiter, parse_remaining};
use super::{Fetched, PublicationSource, RawPublication, RecipientLawyer, SourceError, SourceQuery};
use crate::services::agents::BoxFuture;
use crate::support::cnj::CnjNumber;
use crate::support::oab::{normalize_number, normalize_section};

pub const SOURCE_KEY: &str = "djen";
pub const DEFAULT_BASE_URL: &str = "https://comunicaapi.pje.jus.br/api/v1";

/// "valores válidos: 5 e 100" (`itensPorPagina`).
pub const PAGE_SIZE: u32 = 100;
/// OAB, text and CNJ-number searches are "limitadas em 10000 resultados".
const MAX_PAGES: u32 = 10_000 / PAGE_SIZE;
/// Attempts per page when DJEN answers 429; the limiter backs off (1, 2 minutes...) before each retry.
const MAX_RATE_LIMITED_ATTEMPTS: u32 = 3;

pub struct DjenPublicationSource {
    base_url: String,
    limiter: Arc<RateLimiter>,
}

impl DjenPublicationSource {
    /// The production connector, sharing the one process-wide limiter.
    pub fn new(base_url: impl Into<String>) -> Self {
        Self::with_limiter(base_url, DJEN_LIMITER.clone())
    }

    pub fn with_limiter(base_url: impl Into<String>, limiter: Arc<RateLimiter>) -> Self {
        Self {
            base_url: base_url.into().trim_end_matches('/').to_string(),
            limiter,
        }
    }

    async fn fetch_all(&self, query: &SourceQuery) -> Result<Fetched, SourceError> {
        let mut fetched = Fetched::default();

        for page in 1..=MAX_PAGES {
            let body = self.fetch_page(query, page, &mut fetched).await?;
            let items = body["items"].as_array().cloned().unwrap_or_default();
            let count = body["count"].as_u64().unwrap_or(0);
            let received = items.len();

            fetched.items.extend(items.iter().filter_map(parse_item));

            let seen = u64::from(page - 1) * u64::from(PAGE_SIZE) + received as u64;
            if received < PAGE_SIZE as usize || seen >= count {
                break;
            }
        }

        Ok(fetched)
    }

    async fn fetch_page(&self, query: &SourceQuery, page: u32, fetched: &mut Fetched) -> Result<Value, SourceError> {
        let error = |http_status, reason| SourceError {
            query_kind: query.kind(),
            http_status,
            reason,
        };

        for _ in 0..MAX_RATE_LIMITED_ATTEMPTS {
            let permit = self.limiter.acquire().await;
            let response = client::get(format!("{}/comunicacao", self.base_url))
                .query(query_params(query, page))
                .accept_json()
                .timeout(30.seconds())
                .await;
            fetched.requests += 1;

            // Never `?` a client error: its message may hold the URL (OAB/CNJ) or the start of the body (text)...
            let Ok(response) = response else {
                permit.record(0, None);
                return Err(error(None, "connection failed"));
            };

            let status = response.status().as_u16();
            permit.record(status, parse_remaining(response.header("x-ratelimit-remaining")));
            fetched.http_status = Some(status);

            if status == 429 {
                continue;
            }
            if !response.successful() {
                return Err(error(Some(status), "unexpected status"));
            }

            return response
                .json::<Value>()
                .map_err(|_| error(Some(status), "invalid JSON"));
        }

        Err(error(Some(429), "rate limited"))
    }
}

impl PublicationSource for DjenPublicationSource {
    fn key(&self) -> &'static str {
        SOURCE_KEY
    }

    fn fetch<'a>(&'a self, query: &'a SourceQuery) -> BoxFuture<'a, Result<Fetched, SourceError>> {
        Box::pin(self.fetch_all(query))
    }
}

fn query_params(query: &SourceQuery, page: u32) -> Value {
    let (from, to) = query.range();
    let mut params = json!({
        "dataDisponibilizacaoInicio": from.to_string(),
        "dataDisponibilizacaoFim": to.to_string(),
        "pagina": page,
        "itensPorPagina": PAGE_SIZE,
    });

    match query {
        SourceQuery::ByOab { number, state, .. } => {
            params["numeroOab"] = json!(number);
            params["ufOab"] = json!(state);
        }
        SourceQuery::ByCaseNumber { digits, .. } => {
            params["numeroProcesso"] = json!(digits);
        }
        SourceQuery::ByPartyName { name, .. } => {
            params["nomeParte"] = json!(name);
        }
        SourceQuery::ByCustomTerm { term, .. } => {
            params["texto"] = json!(term);
        }
    }

    params
}

/// Normalises one `items[]` element. Items without an id, tribunal or availability date are skipped.
pub fn parse_item(item: &Value) -> Option<RawPublication> {
    let source_id = match &item["id"] {
        Value::Number(n) => n.to_string(),
        Value::String(s) if !s.trim().is_empty() => s.trim().to_string(),
        _ => return None,
    };
    let tribunal = text(item, "siglaTribunal")?;
    let availability_date = availability_date(item)?;

    let cancelled_on = text(item, "data_cancelamento").and_then(|d| parse_date(&d));
    let cancellation_reason = text(item, "motivo_cancelamento");
    let active = item["ativo"].as_bool().unwrap_or(true);

    Some(RawPublication {
        source_id,
        source_hash: text(item, "hash"),
        source_url: text(item, "link"),
        tribunal,
        court_unit: text(item, "nomeOrgao"),
        court_unit_source_id: scalar(item, "idOrgao"),
        case_number: case_number(item),
        communication_type: text(item, "tipoComunicacao"),
        document_type: text(item, "tipoDocumento"),
        procedural_class: text(item, "nomeClasse"),
        medium: text(item, "meio"),
        availability_date,
        text: item["texto"].as_str().unwrap_or_default().to_string(),
        active,
        cancelled_on,
        cancellation_reason,
        lawyers: recipient_lawyers(item),
        party_names: recipient_parties(item),
        content_sha256: content_sha256(item),
        payload: item.clone(),
    })
}

/// Party names (`destinatarios[].nome`), trimmed and non-empty.
fn recipient_parties(item: &Value) -> Vec<String> {
    item["destinatarios"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| text(p, "nome"))
        .collect()
}

/// The recipient lawyers (`destinatarioadvogados`), normalised.
fn recipient_lawyers(item: &Value) -> Vec<RecipientLawyer> {
    item["destinatarioadvogados"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|entry| {
            let lawyer = &entry["advogado"];
            RecipientLawyer {
                name: text(lawyer, "nome").unwrap_or_default(),
                number: text(lawyer, "numero_oab").and_then(|n| normalize_number(&n)),
                state: text(lawyer, "uf_oab").and_then(|s| normalize_section(&s)),
            }
        })
        .collect()
}

/// Hashes only what a reader would call the content, in a fixed order.
fn content_sha256(item: &Value) -> String {
    let lawyers = sorted_lawyer_keys(item);
    let parties = sorted_party_keys(item);
    let canonical = json!([
        item["texto"],
        item["ativo"],
        item["status"],
        item["motivo_cancelamento"],
        item["data_cancelamento"],
        item["data_disponibilizacao"],
        item["numero_processo"],
        item["tipoComunicacao"],
        item["tipoDocumento"],
        item["nomeOrgao"],
        lawyers,
        parties,
    ]);

    let digest = Sha256::digest(canonical.to_string().as_bytes());
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// Lawyer identity triples (OAB number, state, name), sorted for hashing.
fn sorted_lawyer_keys(item: &Value) -> Vec<(String, String, String)> {
    let mut lawyers: Vec<(String, String, String)> = item["destinatarioadvogados"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|entry| {
            let lawyer = &entry["advogado"];
            (
                text(lawyer, "numero_oab").unwrap_or_default(),
                text(lawyer, "uf_oab").unwrap_or_default(),
                text(lawyer, "nome").unwrap_or_default(),
            )
        })
        .collect();
    lawyers.sort();
    lawyers
}

/// Party pairs (name, role), sorted for hashing.
fn sorted_party_keys(item: &Value) -> Vec<(String, String)> {
    let mut parties: Vec<(String, String)> = item["destinatarios"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|p| (text(p, "nome").unwrap_or_default(), text(p, "polo").unwrap_or_default()))
        .collect();
    parties.sort();
    parties
}

fn availability_date(item: &Value) -> Option<Date> {
    if let Some(date) = text(item, "data_disponibilizacao").and_then(|d| parse_date(&d)) {
        return Some(date);
    }
    text(item, "datadisponibilizacao").and_then(|d| Date::strptime("%d/%m/%Y", d.trim()).ok())
}

/// Accepts `yyyy-mm-dd`, optionally followed by a time.
fn parse_date(value: &str) -> Option<Date> {
    value.trim().get(..10)?.parse().ok()
}

/// Masked CNJ number. Falls back to masking the raw digits when the check digits do not validate, so a
/// tribunal typo never drops a publication; matching then simply finds no case.
fn case_number(item: &Value) -> Option<String> {
    let raw = text(item, "numero_processo").or_else(|| text(item, "numeroprocessocommascara"))?;
    let digits: String = raw.chars().filter(char::is_ascii_digit).collect();
    if digits.len() != 20 {
        return None;
    }

    Some(match CnjNumber::parse(&digits) {
        Ok(number) => number.to_string(),
        Err(_) => format!(
            "{}-{}.{}.{}.{}.{}",
            &digits[0..7],
            &digits[7..9],
            &digits[9..13],
            &digits[13..14],
            &digits[14..16],
            &digits[16..20]
        ),
    })
}

fn text(value: &Value, key: &str) -> Option<String> {
    value[key]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
}

fn scalar(value: &Value, key: &str) -> Option<String> {
    match &value[key] {
        Value::Number(n) => Some(n.to_string()),
        Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_string()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Anonymised item in the shape recorded from the live API on 2026-12-03 (all values synthetic).
    fn item() -> Value {
        json!({
            "id": 900000001,
            "data_disponibilizacao": "2026-12-01",
            "siglaTribunal": "TJSP",
            "tipoComunicacao": "Intimação",
            "nomeOrgao": "1ª Vara Cível de Exemplo",
            "idOrgao": 100001,
            "texto": "<p>Intimação de teste.</p>",
            "numero_processo": "10001233520248260100",
            "meio": "D",
            "link": "https://example.invalid/processo",
            "tipoDocumento": "Despacho",
            "nomeClasse": "PROCEDIMENTO COMUM CÍVEL",
            "codigoClasse": "7",
            "numeroComunicacao": 1,
            "ativo": true,
            "hash": "hashExemplo0001",
            "status": "P",
            "motivo_cancelamento": null,
            "data_cancelamento": null,
            "datadisponibilizacao": "01/12/2026",
            "meiocompleto": "Diário de Justiça Eletrônico Nacional",
            "numeroprocessocommascara": "1000123-35.2024.8.26.0100",
            "destinatarios": [{ "comunicacao_id": 900000001, "nome": "PARTE EXEMPLO A", "polo": "A" }],
            "destinatarioadvogados": [{
                "id": 1, "comunicacao_id": 900000001, "advogado_id": 1,
                "created_at": "2026-11-27T10:00:00", "updated_at": "2026-11-27T10:00:00",
                "advogado": { "id": 1, "nome": "ADVOGADA EXEMPLO UM", "numero_oab": "0999001", "uf_oab": "sp" }
            }]
        })
    }

    #[test]
    fn parses_the_documented_fields() {
        let parsed = parse_item(&item()).expect("parsed");

        assert_eq!(parsed.source_id, "900000001");
        assert_eq!(parsed.tribunal, "TJSP");
        assert_eq!(parsed.availability_date, laravel::time::civil::date(2026, 12, 1));
        assert_eq!(parsed.case_number.as_deref(), Some("1000123-35.2024.8.26.0100"));
        assert_eq!(parsed.court_unit_source_id.as_deref(), Some("100001"));
        assert_eq!(parsed.lawyers[0].number.as_deref(), Some("999001"));
        assert_eq!(parsed.lawyers[0].state.as_deref(), Some("SP"));
        assert!(!parsed.is_cancelled());
    }

    #[test]
    fn falls_back_to_the_brazilian_date_field() {
        let mut value = item();
        value["data_disponibilizacao"] = Value::Null;
        let parsed = parse_item(&value).expect("parsed");
        assert_eq!(parsed.availability_date, laravel::time::civil::date(2026, 12, 1));
    }

    #[test]
    fn detects_cancellation() {
        let mut value = item();
        value["ativo"] = json!(false);
        value["data_cancelamento"] = json!("2026-12-02T09:00:00");
        value["motivo_cancelamento"] = json!("Publicado por engano");
        let parsed = parse_item(&value).expect("parsed");

        assert!(parsed.is_cancelled());
        assert_eq!(parsed.cancelled_on, Some(laravel::time::civil::date(2026, 12, 2)));
    }

    #[test]
    fn bookkeeping_fields_do_not_change_the_content_hash() {
        let base = parse_item(&item()).unwrap().content_sha256;

        let mut touched = item();
        touched["destinatarioadvogados"][0]["updated_at"] = json!("2026-12-02T08:00:00");
        assert_eq!(parse_item(&touched).unwrap().content_sha256, base);

        let mut edited = item();
        edited["texto"] = json!("<p>Outro texto.</p>");
        assert_ne!(parse_item(&edited).unwrap().content_sha256, base);
    }

    #[test]
    fn skips_items_without_id_or_date() {
        let mut value = item();
        value["id"] = Value::Null;
        assert!(parse_item(&value).is_none());

        let mut value = item();
        value["data_disponibilizacao"] = Value::Null;
        value["datadisponibilizacao"] = Value::Null;
        assert!(parse_item(&value).is_none());
    }

    #[test]
    fn maps_party_name_and_custom_term_query_params() {
        let date = laravel::time::civil::date(2026, 12, 1);
        let party = SourceQuery::ByPartyName {
            name: "Maria Silva".into(),
            from: date,
            to: date,
        };
        let p_params = query_params(&party, 2);
        assert_eq!(p_params["nomeParte"], json!("Maria Silva"));
        assert_eq!(p_params["pagina"], json!(2));
        assert_eq!(p_params["itensPorPagina"], json!(PAGE_SIZE));

        let term = SourceQuery::ByCustomTerm {
            term: "Recuperação Judicial".into(),
            from: date,
            to: date,
        };
        let t_params = query_params(&term, 1);
        assert_eq!(t_params["texto"], json!("Recuperação Judicial"));
    }

    #[test]
    fn masks_numbers_whose_check_digits_fail() {
        let mut value = item();
        value["numero_processo"] = json!("10001233620248260100");
        let parsed = parse_item(&value).unwrap();
        assert_eq!(parsed.case_number.as_deref(), Some("1000123-36.2024.8.26.0100"));
    }
}
