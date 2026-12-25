//! Domicílio Judicial Eletrônico API for client companies (#82, ADR 0020, `docs/domain/domicilio.md`).
//!
//! Every call goes through [`DomicilioApi`], registered in the container as `dyn DomicilioApi` (the real
//! [`client::DomicilioClient`] in production, [`fake::FakeDomicilioApi`] in tests). Three operations exist:
//!
//! - [`DomicilioApi::list`]: the **metadata listing**, the only call the scheduled job ever makes (#81 J2). Items are
//!   parsed through a whitelist ([`parse_item`]): the links to the full text (`linksDocumentos`) and the parties'
//!   data in the same response are dropped and never stored, and nothing ever follows a link (opening a link
//!   registers ciência, per the PDPJ manual: "uma comunicação será considerada 'ciente' quando a URL for aberta").
//! - [`DomicilioApi::open`]: "Abrir teor" (J3). Called only by `law::domicilio_openings::store`, after the lawyer's
//!   confirmation. It registers ciência in the client's name.
//! - [`DomicilioApi::whoami`]: the connection test, which also returns the institution's `tenantId`.

pub mod client;
pub mod counting;
pub mod evaluation;
pub mod fake;
pub mod keys;
pub mod opening;
pub mod outcomes;
mod pairing;
pub mod sync;

use std::fmt;

use laravel::time::Timestamp;
use laravel::time::civil::Date;
use serde_json::Value;

use crate::models::domicilio::{
    CommunicationContent, TYPE_CITATION, TYPE_INTIMATION, TYPE_IPTA, TYPE_NOTIFICATION, TYPE_VISTA,
};
use crate::services::agents::BoxFuture;

pub use client::DomicilioClient;
pub use fake::FakeDomicilioApi;

/// "Maximo 7 dias, valores acima serao desconsiderados" (`dataFim`, production OpenAPI).
pub const MAX_WINDOW_DAYS: i64 = 7;

/// Who calls and on whose behalf. Built per call from the encrypted credential row; never logged (no `Debug`).
pub struct ApiAuth {
    pub client_id: String,
    pub client_secret: String,
    /// 11 digits: the `On-behalf-Of` header, "o CPF do usuário em nome de quem a operação está sendo executada".
    pub on_behalf_of: String,
    /// `tenantId` header, from [`DomicilioApi::whoami`]. Required by the listing and the opening.
    pub tenant_id: Option<String>,
    /// The client company's CNPJ, to pick its profile in `GET /api/v1/eu`.
    pub cnpj: String,
}

/// One listing window, inclusive, at most [`MAX_WINDOW_DAYS`] days.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListQuery {
    pub from: Date,
    pub to: Date,
}

/// A date-time as the portal sends it (`2022-06-08T00:00:00Z`), kept with its literal date. The court-local date is
/// resolved by the caller, which knows the court's zone (#103 G1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PortalInstant {
    pub literal: Date,
    pub instant: Option<Timestamp>,
}

impl PortalInstant {
    /// The earlier of the literal date and the date in `time_zone`: a UTC midnight is the previous evening in
    /// Brazil, and the earlier date gives the earlier fatal date when the two disagree (#81 rule).
    pub fn date_in(&self, time_zone: &str) -> Date {
        let local = self
            .instant
            .and_then(|instant| instant.in_tz(time_zone).ok())
            .map(|zoned| zoned.date());
        local.map_or(self.literal, |local| local.min(self.literal))
    }
}

/// A listed communication, reduced to the metadata ActaZ keeps (J2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListedCommunication {
    /// `numeroComunicacao`.
    pub source_id: String,
    /// `numeroProcesso`, as sent.
    pub process: String,
    pub court_name: Option<String>,
    pub court_unit: Option<String>,
    /// One of the `TYPE_*` constants of `models::domicilio`.
    pub communication_type: String,
    pub intimation_kind: Option<String>,
    pub personal: Option<bool>,
    pub sealed_at_source: bool,
    pub term_length: Option<i32>,
    pub term_unit: Option<String>,
    pub sent: PortalInstant,
    pub ciencia_due_on: Option<Date>,
    pub status: String,
    pub aware: Option<PortalInstant>,
    pub tacit: bool,
}

/// What an opening returned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OpenResult {
    /// HTTP 200: the full text's links. Ciência was registered now.
    Opened(CommunicationContent),
    /// HTTP 422, "Entidade não pode ser processada, pois já esta aceita": ciência was already taken elsewhere.
    AlreadyOpened,
}

/// A failed call. Holds no URL, header or body: they carry the CPF, credentials and case data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApiError {
    pub operation: &'static str,
    pub http_status: Option<u16>,
    pub reason: &'static str,
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.http_status {
            Some(status) => write!(
                f,
                "domicílio {} failed: {} (HTTP {status})",
                self.operation, self.reason
            ),
            None => write!(f, "domicílio {} failed: {}", self.operation, self.reason),
        }
    }
}

impl std::error::Error for ApiError {}

impl ApiError {
    /// pt-BR message for the UI.
    pub fn message_pt(&self) -> String {
        match self.http_status {
            Some(401 | 403) => "O Domicílio recusou as credenciais ou o CPF do representante.".to_string(),
            Some(429) => "O Domicílio limitou as requisições; tente novamente em alguns minutos.".to_string(),
            Some(status) => format!("O Domicílio respondeu com erro (HTTP {status})."),
            None => "Não foi possível conectar ao Domicílio Judicial Eletrônico.".to_string(),
        }
    }
}

pub trait DomicilioApi: Send + Sync {
    /// The metadata listing for one window (all pages). Never opens anything.
    fn list<'a>(
        &'a self,
        auth: &'a ApiAuth,
        query: &'a ListQuery,
    ) -> BoxFuture<'a, Result<Vec<ListedCommunication>, ApiError>>;

    /// "Abrir teor": **registers ciência**. Only after a lawyer's explicit confirmation (J3).
    fn open<'a>(
        &'a self,
        auth: &'a ApiAuth,
        process: &'a str,
        communication: &'a str,
    ) -> BoxFuture<'a, Result<OpenResult, ApiError>>;

    /// Checks the credentials and returns the company's `tenantId`.
    fn whoami<'a>(&'a self, auth: &'a ApiAuth) -> BoxFuture<'a, Result<String, ApiError>>;
}

/// Whitelist parser of one `ComunicacaoProcessualViewModel`. Every field not read here (the links to the full
/// text, parties, lawyers, judge, cause value...) is dropped. `None` when the item lacks an id, a process or a date.
pub fn parse_item(item: &Value) -> Option<ListedCommunication> {
    let source_id = text(item, "numeroComunicacao")?;
    let process = text(item, "numeroProcesso")?;
    let sent = portal_instant(item.get("dataComunicacao")?.as_str()?)?;

    Some(ListedCommunication {
        source_id,
        process,
        court_name: text(item, "tribunalOrigem"),
        court_unit: text(item, "varaJudicial"),
        communication_type: communication_type(item.get("tipoComunicacao").and_then(Value::as_str)),
        intimation_kind: text(item, "tipoIntimacao"),
        personal: item.get("ehComunicacaoPessoal").and_then(Value::as_bool),
        sealed_at_source: item.get("segredoJustica").and_then(Value::as_bool).unwrap_or(false)
            || text(item, "nivelSigilo").is_some_and(|level| !level.starts_with('0')),
        term_length: item
            .get("prazo")
            .and_then(Value::as_i64)
            .and_then(|n| i32::try_from(n).ok()),
        term_unit: text(item, "tipoPrazo"),
        sent,
        ciencia_due_on: item
            .get("dataFinalCiencia")
            .and_then(Value::as_str)
            .and_then(parse_date),
        status: text(item, "status").unwrap_or_else(|| "EM_CURSO".to_string()),
        aware: item.get("dataCiente").and_then(Value::as_str).and_then(portal_instant),
        tacit: item
            .get("foiCienciaAutomatica")
            .and_then(Value::as_bool)
            .unwrap_or(false)
            || text(item, "cienciaAutomatica").as_deref() == Some("S"),
    })
}

fn text(item: &Value, key: &str) -> Option<String> {
    item.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn communication_type(value: Option<&str>) -> String {
    match value.map(str::trim) {
        Some("CITACAO" | "C") => TYPE_CITATION,
        Some("INTIMACAO" | "I") => TYPE_INTIMATION,
        Some("NOTIFICACAO" | "N") => TYPE_NOTIFICATION,
        Some("VISTA" | "V") => TYPE_VISTA,
        Some("IPTA" | "T") => TYPE_IPTA,
        // An unknown type is treated as an intimation: it then gets the tacit 10-day rule, never "no deadline".
        _ => TYPE_INTIMATION,
    }
    .to_string()
}

/// `2022-06-08T00:00:00Z`, `2022-06-08`, or `08-06-2022` / `08/06/2022`.
fn portal_instant(value: &str) -> Option<PortalInstant> {
    let value = value.trim();
    let literal = parse_date(value.get(..10)?)?;
    let instant = if value.len() > 10 {
        value.parse::<Timestamp>().ok()
    } else {
        None
    };
    Some(PortalInstant { literal, instant })
}

fn parse_date(value: &str) -> Option<Date> {
    let value = value.trim();
    if let Ok(date) = value.get(..10).unwrap_or(value).parse::<Date>() {
        return Some(date);
    }
    let mut parts = value.split(['-', '/']);
    let day: i8 = parts.next()?.parse().ok()?;
    let month: i8 = parts.next()?.parse().ok()?;
    let year: i16 = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Date::new(year, month, day).ok()
}

#[cfg(test)]
mod tests {
    use laravel::time::civil::date;
    use serde_json::json;

    use super::*;

    fn listed() -> Value {
        json!({
            "numeroComunicacao": "0800854512021820512320220001",
            "numeroProcesso": "00012345620268260100",
            "documentoDestinatario": "11222333000181",
            "nomeDestinatario": "Empresa X",
            "tribunalOrigem": "Tribunal de Justiça do Estado de São Paulo",
            "varaJudicial": "1ª Vara Cível",
            "autoresReclamantes": [{ "nome": "Fulano de Tal", "documento": "52998224725" }],
            "reus": [{ "nome": "Empresa X" }],
            "magistrado": "Juiz Y",
            "valorCausa": "100000.00",
            "tipoComunicacao": "CITACAO",
            "dataComunicacao": "2027-03-08T00:00:00Z",
            "dataFinalCiencia": "11-03-2027",
            "prazo": 15,
            "tipoPrazo": "DIAS",
            "segredoJustica": false,
            "status": "EM_CURSO",
            "linksDocumentos": ["https://tribunal.example/teor/abc"],
            "linksDocumentosAdicionais": ["https://tribunal.example/anexo/def"],
            "ehComunicacaoPessoal": true
        })
    }

    #[test]
    fn keeps_metadata_and_drops_links_and_parties() {
        let item = parse_item(&listed()).expect("parsed");

        assert_eq!(item.source_id, "0800854512021820512320220001");
        assert_eq!(item.communication_type, TYPE_CITATION);
        assert_eq!(item.sent.literal, date(2027, 3, 8));
        assert_eq!(item.ciencia_due_on, Some(date(2027, 3, 11)));
        assert_eq!(item.term_length, Some(15));
        assert_eq!(item.term_unit.as_deref(), Some("DIAS"));
        assert_eq!(item.personal, Some(true));

        let debug = format!("{item:?}");
        for dropped in ["tribunal.example", "Fulano", "52998224725", "Juiz Y", "100000"] {
            assert!(!debug.contains(dropped), "{dropped} must not survive parsing");
        }
    }

    #[test]
    fn a_utc_midnight_is_read_on_the_earlier_date() {
        let item = parse_item(&listed()).expect("parsed");
        // 08/03/2027 00:00 UTC is 07/03 21:00 in São Paulo: the earlier date wins.
        assert_eq!(item.sent.date_in("America/Sao_Paulo"), date(2027, 3, 7));
        let plain = portal_instant("2027-03-08").expect("date");
        assert_eq!(plain.date_in("America/Sao_Paulo"), date(2027, 3, 8));
        let afternoon = portal_instant("2027-03-08T15:00:00Z").expect("instant");
        assert_eq!(afternoon.date_in("America/Sao_Paulo"), date(2027, 3, 8));
    }

    #[test]
    fn sealed_flags_and_unknown_types() {
        let mut item = listed();
        item["segredoJustica"] = json!(false);
        item["nivelSigilo"] = json!("1 - Segredo");
        item["tipoComunicacao"] = json!("OUTRO");
        let parsed = parse_item(&item).expect("parsed");
        assert!(parsed.sealed_at_source);
        assert_eq!(parsed.communication_type, TYPE_INTIMATION);

        item["numeroComunicacao"] = json!("");
        assert!(parse_item(&item).is_none());
    }
}
