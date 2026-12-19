//! The real Domicílio Judicial Eletrônico client (#82).
//!
//! Endpoints, from the CNJ's production OpenAPI ("PDPJ - Domicílio Eletrônico" 1.0,
//! `https://gateway.cloud.pje.jus.br/domicilio-eletronico/v3/api-docs`, checked 2026-12-03, identical paths in the
//! homologation spec) and the PDPJ integration manual (`https://docs.pdpj.jus.br/servicos-negociais/domicilio-judicial-eletronico/`,
//! checked 2026-12-03, the version that replaced the credentials on 31/03/2026 through Gestão de Clientes):
//!
//! | Operation | Request |
//! | --- | --- |
//! | Token | `POST {token_url}` form `grant_type=client_credentials`, `client_id`, `client_secret` |
//! | Who am I (tenant) | `GET /api/v1/eu` |
//! | Listing (metadata) | `GET /api/v1/comunicacoes?dataInicio&dataFim&statusCiente=A&page&size`, header `tenantId` |
//! | Full text (**registers ciência**) | `PUT /api/v1/processos/{numeroProcesso}/comunicacoes/{numeroComunicacao}`, header `tenantId` |
//!
//! Every request carries `On-behalf-Of: <CPF>` ("Todas as requisições à API deverão incluir de forma obrigatória").
//!
//! TODO(homologation): before `DOMICILIO_SYNC_ENABLED` is ever turned on in production, run the test #81 J2
//! requires in the CNJ homologation environment (`https://gateway.stg.cloud.pje.jus.br/domicilio-eletronico-hml`,
//! SSO `https://sso.stg.cloud.pje.jus.br/auth/realms/pje/protocol/openid-connect/token`):
//! 1. the listing leaves the communication `EM_CURSO` (no ciência);
//! 2. the PUT path takes the listed `numeroProcesso` and `numeroComunicacao` as they come (the spec calls them
//!    "GUID", its examples are CNJ digits);
//! 3. whether `dataComunicacao` at `T00:00:00Z` is a date or an instant (ActaZ reads the earlier of the two);
//! 4. the gateway's rate limit (not documented; the GeCli API gateway applies one).

use std::sync::{Arc, LazyLock};

use laravel::config::Section;
use laravel::container::singleton;
use laravel::http::client;
use laravel::prelude::*;
use serde_json::Value;

use super::{ApiAuth, ApiError, DomicilioApi, ListQuery, ListedCommunication, OpenResult, parse_item};
use crate::config::services::Domicilio;
use crate::models::domicilio::CommunicationContent;
use crate::services::agents::BoxFuture;
use crate::services::publications::rate_limiter::{RateLimiter, SystemClock, parse_remaining};

pub const WHOAMI_PATH: &str = "/api/v1/eu";
pub const LIST_PATH: &str = "/api/v1/comunicacoes";

/// The full-text path. Calling it registers ciência (Res. CNJ 455/2022 Art. 20 caput).
pub fn open_path(process: &str, communication: &str) -> String {
    format!(
        "/api/v1/processos/{}/comunicacoes/{}",
        url_segment(process),
        url_segment(communication)
    )
}

pub const PAGE_SIZE: u32 = 100;
/// A safety stop: 50 pages of 100 in one 7-day window is far beyond one company's volume.
const MAX_PAGES: u32 = 50;
const MAX_RATE_LIMITED_ATTEMPTS: u32 = 3;

/// One process-wide limiter for the Domicílio, separate from DJEN's (each API has its own budget). Same policy as
/// `DJEN_LIMITER`: a 20-a-minute token bucket, a pause when the window is spent, exponential backoff on 429.
pub static DOMICILIO_LIMITER: LazyLock<Arc<RateLimiter>> =
    LazyLock::new(|| Arc::new(RateLimiter::new(Arc::new(SystemClock::default()))));

pub struct DomicilioClient {
    base_url: String,
    token_url: String,
    limiter: Arc<RateLimiter>,
}

#[singleton(as = dyn DomicilioApi)]
async fn domicilio_client(config: Section<Domicilio>) -> laravel::Result<DomicilioClient> {
    Ok(DomicilioClient::new(config.base_url.clone(), config.token_url.clone()))
}

impl DomicilioClient {
    pub fn new(base_url: impl Into<String>, token_url: impl Into<String>) -> Self {
        Self::with_limiter(base_url, token_url, DOMICILIO_LIMITER.clone())
    }

    pub fn with_limiter(base_url: impl Into<String>, token_url: impl Into<String>, limiter: Arc<RateLimiter>) -> Self {
        Self {
            base_url: base_url.into().trim_end_matches('/').to_string(),
            token_url: token_url.into(),
            limiter,
        }
    }

    async fn token(&self, auth: &ApiAuth, operation: &'static str) -> Result<String, ApiError> {
        let permit = self.limiter.acquire().await;
        let response = client::post(&self.token_url)
            .form([
                ("grant_type", "client_credentials"),
                ("client_id", auth.client_id.as_str()),
                ("client_secret", auth.client_secret.as_str()),
            ])
            .accept_json()
            .timeout(30.seconds())
            .await;
        let response = match response {
            Ok(response) => response,
            Err(_) => {
                permit.record(0, None);
                return Err(error(operation, None, "token: connection failed"));
            }
        };
        let status = response.status().as_u16();
        permit.record(status, parse_remaining(response.header("x-ratelimit-remaining")));
        if !response.successful() {
            return Err(error(operation, Some(status), "token refused"));
        }
        response
            .json::<Value>()
            .ok()
            .and_then(|body| body["access_token"].as_str().map(str::to_string))
            .ok_or_else(|| error(operation, Some(status), "token: invalid JSON"))
    }

    /// One authenticated request through the limiter, retrying 429s. `send` builds and sends the request.
    async fn call<F, Fut>(&self, operation: &'static str, send: F) -> Result<client::Response, ApiError>
    where
        F: Fn() -> Fut,
        Fut: IntoFuture<Output = Result<client::Response, laravel::http::client::Error>>,
    {
        for _ in 0..MAX_RATE_LIMITED_ATTEMPTS {
            let permit = self.limiter.acquire().await;
            // Never `?` a client error: its message may hold the URL (case number) or headers (CPF)...
            let response = match send().await {
                Ok(response) => response,
                Err(_) => {
                    permit.record(0, None);
                    return Err(error(operation, None, "connection failed"));
                }
            };
            let status = response.status().as_u16();
            permit.record(status, parse_remaining(response.header("x-ratelimit-remaining")));
            if status == 429 {
                continue;
            }
            return Ok(response);
        }
        Err(error(operation, Some(429), "rate limited"))
    }

    async fn list_all(&self, auth: &ApiAuth, query: &ListQuery) -> Result<Vec<ListedCommunication>, ApiError> {
        let tenant = auth
            .tenant_id
            .clone()
            .ok_or_else(|| error("list", None, "missing tenant"))?;
        let token = self.token(auth, "list").await?;
        let mut items = Vec::new();

        for page in 0..MAX_PAGES {
            let body = self.list_page(auth, query, &tenant, &token, page).await?;
            let data = body["data"].as_array().cloned().unwrap_or_default();
            let received = data.len();
            items.extend(data.iter().filter_map(parse_item));

            let total_pages = body["page"]["totalPages"].as_u64().unwrap_or(0);
            if received < PAGE_SIZE as usize || u64::from(page) + 1 >= total_pages {
                break;
            }
        }

        Ok(items)
    }

    /// One page of the listing, as JSON.
    async fn list_page(
        &self,
        auth: &ApiAuth,
        query: &ListQuery,
        tenant: &str,
        token: &str,
        page: u32,
    ) -> Result<Value, ApiError> {
        let url = format!("{}{LIST_PATH}", self.base_url);
        let params = [
            ("dataInicio", format!("{}T00:00:00Z", query.from)),
            ("dataFim", format!("{}T23:59:59Z", query.to)),
            ("statusCiente", "A".to_string()),
            ("page", page.to_string()),
            ("size", PAGE_SIZE.to_string()),
        ];
        let response = self
            .call("list", || {
                client::get(&url)
                    .query(params.clone())
                    .token(token)
                    .header("On-behalf-Of", auth.on_behalf_of.as_str())
                    .header("tenantId", tenant)
                    .accept_json()
                    .timeout(30.seconds())
            })
            .await?;
        let status = response.status().as_u16();
        if !response.successful() {
            return Err(error("list", Some(status), "unexpected status"));
        }
        response
            .json::<Value>()
            .map_err(|_| error("list", Some(status), "invalid JSON"))
    }

    async fn open_one(&self, auth: &ApiAuth, process: &str, communication: &str) -> Result<OpenResult, ApiError> {
        let tenant = auth
            .tenant_id
            .clone()
            .ok_or_else(|| error("open", None, "missing tenant"))?;
        let token = self.token(auth, "open").await?;
        let url = format!("{}{}", self.base_url, open_path(process, communication));
        let response = self
            .call("open", || {
                client::put(&url)
                    .token(&token)
                    .header("On-behalf-Of", auth.on_behalf_of.as_str())
                    .header("tenantId", tenant.as_str())
                    .accept_json()
                    .timeout(30.seconds())
            })
            .await?;
        let status = response.status().as_u16();
        if status == 422 {
            return Ok(OpenResult::AlreadyOpened);
        }
        if !response.successful() {
            return Err(error("open", Some(status), "unexpected status"));
        }
        let body = response
            .json::<Value>()
            .map_err(|_| error("open", Some(status), "invalid JSON"))?;
        Ok(OpenResult::Opened(CommunicationContent {
            links: strings(&body["linksDocumentos"]),
            additional_links: strings(&body["linksDocumentosAdicionais"]),
        }))
    }

    async fn tenant(&self, auth: &ApiAuth) -> Result<String, ApiError> {
        let token = self.token(auth, "whoami").await?;
        let url = format!("{}{WHOAMI_PATH}", self.base_url);
        let response = self
            .call("whoami", || {
                client::get(&url)
                    .token(&token)
                    .header("On-behalf-Of", auth.on_behalf_of.as_str())
                    .accept_json()
                    .timeout(30.seconds())
            })
            .await?;
        let status = response.status().as_u16();
        if !response.successful() {
            return Err(error("whoami", Some(status), "unexpected status"));
        }
        let body = response
            .json::<Value>()
            .map_err(|_| error("whoami", Some(status), "invalid JSON"))?;
        tenant_from(&body, &auth.cnpj).ok_or_else(|| error("whoami", Some(status), "no tenant for the CNPJ"))
    }
}

impl DomicilioApi for DomicilioClient {
    fn list<'a>(
        &'a self,
        auth: &'a ApiAuth,
        query: &'a ListQuery,
    ) -> BoxFuture<'a, Result<Vec<ListedCommunication>, ApiError>> {
        Box::pin(self.list_all(auth, query))
    }

    fn open<'a>(
        &'a self,
        auth: &'a ApiAuth,
        process: &'a str,
        communication: &'a str,
    ) -> BoxFuture<'a, Result<OpenResult, ApiError>> {
        Box::pin(self.open_one(auth, process, communication))
    }

    fn whoami<'a>(&'a self, auth: &'a ApiAuth) -> BoxFuture<'a, Result<String, ApiError>> {
        Box::pin(self.tenant(auth))
    }
}

/// The `tenantId` of the profile whose `documento` is the company's CNPJ (`UsuarioPerfilViewModel.perfis[]`).
pub fn tenant_from(body: &Value, cnpj: &str) -> Option<String> {
    let profiles = body["perfis"].as_array()?;
    let digits = |s: &str| s.chars().filter(char::is_ascii_digit).collect::<String>();
    profiles
        .iter()
        .find(|p| p["documento"].as_str().is_some_and(|d| digits(d) == cnpj))
        .and_then(|p| p["tenantId"].as_str())
        .map(str::to_string)
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .map(|items| items.iter().filter_map(Value::as_str).map(str::to_string).collect())
        .unwrap_or_default()
}

/// Only digits, letters and `-` reach a path segment.
fn url_segment(value: &str) -> String {
    value
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .collect()
}

fn error(operation: &'static str, http_status: Option<u16>, reason: &'static str) -> ApiError {
    ApiError {
        operation,
        http_status,
        reason,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_open_path_keeps_only_safe_characters() {
        assert_eq!(
            open_path("0001234-56.2026.8.26.0100", "abc/../x"),
            "/api/v1/processos/0001234-5620268260100/comunicacoes/abcx"
        );
    }

    #[test]
    fn the_tenant_is_the_profile_of_the_companys_cnpj() {
        let body = json!({ "perfis": [
            { "documento": "99.999.999/0001-91", "tenantId": "other" },
            { "documento": "11222333000181", "tenantId": "3fa85f64-5717-4562-b3fc-2c963f66afa6" }
        ]});
        assert_eq!(
            tenant_from(&body, "11222333000181").as_deref(),
            Some("3fa85f64-5717-4562-b3fc-2c963f66afa6")
        );
        assert_eq!(tenant_from(&body, "00000000000000"), None);
    }
}
