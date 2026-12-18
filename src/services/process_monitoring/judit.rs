//! Judit adapter for [`ProcessDataSource`] (#70, ADR 0073). Thin by design: every endpoint path, header and JSON field
//! below is UNVERIFIED against a Judit sandbox (see the PR's known gaps), so all of it is isolated in this file and
//! nowhere else. Docs consulted: <https://docs.judit.io/> (case lookup by CNJ, asynchronous requests).
//!
//! The API key is sent in a sensitive header and is never logged, printed or stored. Errors carry a fixed reason code
//! only: no URL, no response body and no CNJ number.

use std::time::Duration;

use laravel::http::client::reqwest;
use laravel::http::client::reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use serde_json::{Value, json};

use super::{
    BoxFuture, MovementQuery, ProcessDataSource, REASON_BAD_RESPONSE, REASON_PENDING, REASON_RATE_LIMITED,
    REASON_UNAUTHORIZED, REASON_UNAVAILABLE, RawMovement, SourceError,
};

pub const SOURCE_KEY: &str = "judit";

const TIMEOUT_SECS: u64 = 20;
/// The lookup is asynchronous: read the answer a few times, then leave it for the next daily cycle.
const READ_ATTEMPTS: u32 = 3;
const READ_DELAY: Duration = Duration::from_secs(2);
const MAX_STEPS: usize = 500;

pub struct JuditProcessDataSource {
    client: reqwest::Client,
    base_url: String,
    key: String,
}

impl JuditProcessDataSource {
    pub fn new(base_url: &str, key: &str) -> laravel::Result<Self> {
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(TIMEOUT_SECS))
            .build()
            .map_err(|_| laravel::abort_with(500, "Failed to initialize process monitoring HTTP client"))?;
        Ok(Self {
            client,
            base_url: base_url.trim_end_matches('/').to_string(),
            key: key.trim().to_string(),
        })
    }

    fn headers(&self) -> Result<HeaderMap, SourceError> {
        let mut value = HeaderValue::from_str(&self.key).map_err(|_| SourceError {
            http_status: None,
            reason: REASON_UNAUTHORIZED,
        })?;
        value.set_sensitive(true);
        let mut headers = HeaderMap::new();
        // UNVERIFIED header name.
        headers.insert(HeaderName::from_static("api-key"), value);
        Ok(headers)
    }

    fn status_error(status: u16) -> SourceError {
        let reason = match status {
            429 => REASON_RATE_LIMITED,
            401 | 403 => REASON_UNAUTHORIZED,
            _ => REASON_UNAVAILABLE,
        };
        SourceError {
            http_status: Some(status),
            reason,
        }
    }

    async fn get_json(&self, response: reqwest::Response) -> Result<Value, SourceError> {
        let status = response.status().as_u16();
        if !(200..300).contains(&status) {
            return Err(Self::status_error(status));
        }
        response.json().await.map_err(|_| SourceError {
            http_status: Some(status),
            reason: REASON_BAD_RESPONSE,
        })
    }

    async fn lookup(&self, query: &MovementQuery) -> Result<Vec<RawMovement>, SourceError> {
        let created = self.create_request(query).await?;
        let request_id = provider_request_id(&created)?;

        for attempt in 0..READ_ATTEMPTS {
            if attempt > 0 {
                tokio::time::sleep(READ_DELAY).await;
            }
            let value = self.read_responses(&request_id).await?;
            if let Some(movements) = parse_steps(&value) {
                return Ok(movements);
            }
        }
        Err(SourceError {
            http_status: None,
            reason: REASON_PENDING,
        })
    }

    async fn create_request(&self, query: &MovementQuery) -> Result<Value, SourceError> {
        // UNVERIFIED: request body of the lookup by CNJ number. Only the CNJ digits leave ActaZ.
        let body = json!({
            "search": {
                "search_type": "lawsuit_cnj",
                "search_key": query.cnj_digits,
                "response_type": "lawsuit",
            }
        });
        let created = self
            .client
            .post(format!("{}/requests", self.base_url))
            .headers(self.headers()?)
            .json(&body)
            .send()
            .await
            .map_err(|_| SourceError {
                http_status: None,
                reason: REASON_UNAVAILABLE,
            })?;
        self.get_json(created).await
    }

    async fn read_responses(&self, request_id: &str) -> Result<Value, SourceError> {
        let read = self
            .client
            // `request_id` was checked by `provider_request_id` to be alphanumeric and dashes only.
            .get(format!(
                "{}/responses?request_id={request_id}&page_size=100",
                self.base_url
            ))
            .headers(self.headers()?)
            .send()
            .await
            .map_err(|_| SourceError {
                http_status: None,
                reason: REASON_UNAVAILABLE,
            })?;
        self.get_json(read).await
    }
}

/// The lookup's request id, which is only used in a URL: non-empty, short, and alphanumeric or dashes.
fn provider_request_id(created: &Value) -> Result<String, SourceError> {
    let id = created
        .get("request_id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty() && id.len() <= 80 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
        .ok_or(SourceError {
            http_status: None,
            reason: REASON_BAD_RESPONSE,
        })?;
    Ok(id.to_string())
}

/// UNVERIFIED response shape: `page_data[].response_data.steps[]` with `step_id`, `step_date` (RFC 3339 or a plain
/// date), `step_type` and `content`. `None` while the provider has not finished the lookup.
fn parse_steps(value: &Value) -> Option<Vec<RawMovement>> {
    let pages = value.get("page_data")?.as_array()?;
    let mut out = Vec::new();
    for page in pages {
        let Some(steps) = page.pointer("/response_data/steps").and_then(Value::as_array) else {
            continue;
        };
        for step in steps.iter().take(MAX_STEPS) {
            let id = step.get("step_id").and_then(Value::as_str).unwrap_or_default();
            let date = step.get("step_date").and_then(Value::as_str).unwrap_or_default();
            let content = step.get("content").and_then(Value::as_str).unwrap_or_default();
            let Some(occurred_unix) = parse_unix(date) else {
                continue;
            };
            if id.is_empty() || content.trim().is_empty() {
                continue;
            }
            out.push(RawMovement {
                source_movement_id: id.to_string(),
                occurred_unix,
                code: step
                    .get("step_type")
                    .and_then(Value::as_str)
                    .filter(|code| !code.is_empty())
                    .map(str::to_string),
                description: content.to_string(),
            });
        }
    }
    Some(out)
}

fn parse_unix(text: &str) -> Option<i64> {
    if let Ok(at) = text.parse::<laravel::time::Timestamp>() {
        return Some(at.as_second());
    }
    // A plain date means midnight in São Paulo.
    let date = text.get(..10)?.parse::<laravel::time::civil::Date>().ok()?;
    let zoned = date.at(0, 0, 0, 0).in_tz("America/Sao_Paulo").ok()?;
    Some(zoned.timestamp().as_second())
}

impl ProcessDataSource for JuditProcessDataSource {
    fn key(&self) -> &'static str {
        SOURCE_KEY
    }

    fn fetch<'a>(&'a self, query: &'a MovementQuery) -> BoxFuture<'a, Result<Vec<RawMovement>, SourceError>> {
        Box::pin(self.lookup(query))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_assumed_shape_and_skips_incomplete_steps() {
        let value: Value = serde_json::from_str(
            r#"{"page_data": [{"response_data": {"steps": [
            {"step_id": "a1", "step_date": "2026-12-01T13:00:00Z", "step_type": "Juntada", "content": "Petição juntada"},
            {"step_id": "", "step_date": "2026-12-01", "content": "sem id"},
            {"step_id": "a2", "step_date": "not a date", "content": "sem data"},
            {"step_id": "a3", "step_date": "2026-12-02", "content": "Conclusos"}
        ]}}]}"#,
        )
        .expect("fixture");
        let movements = parse_steps(&value).expect("ready");
        assert_eq!(movements.len(), 2);
        assert_eq!(movements[0].source_movement_id, "a1");
        assert_eq!(movements[0].code.as_deref(), Some("Juntada"));
        assert_eq!(movements[1].source_movement_id, "a3");
        assert!(parse_steps(&json!({"status": "processing"})).is_none());
    }
}
