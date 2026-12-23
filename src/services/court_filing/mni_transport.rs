//! Real HTTPS SOAP transport for PJe MNI 2.2.2 (`LiveMniTransport`) (#436, ADR 0079).
//!
//! Security & safety guarantees:
//! - TLS certificate verification is always on (`https_only(true)`, never disables cert checks).
//! - HTTP redirects are disabled (`redirect::Policy::none()`); any 3xx becomes `CaptchaOrBlock`.
//! - Explicit connect (10 s) and request (60 s) timeouts; zero automatic retries.
//! - Streamed response reader capped at `MAX_MNI_RESPONSE_BYTES` (10 MiB); oversized replies abort
//!   immediately with `ResponseTooLarge` (`handoff_required`).
//! - Fixed endpoint allowlist (`is_allowlisted_endpoint`); never accepts arbitrary URLs.
//! - Request/response bodies and credentials are never logged or returned in error strings.

use std::error::Error as StdError;
use std::io::Read;
use std::sync::Arc;

use flate2::read::GzDecoder;
use laravel::http::client::{Client, Error as HttpError, StreamedResponse, reqwest};
use laravel::prelude::*;
use laravel::stream::TryStreamExt;

use crate::services::court_filing::BoxFuture;
use crate::services::court_filing::credentials::SecretBytes;
use crate::services::court_filing::mni_cert::{IcpBrasilA1CertificateProvider, MniCertificateProvider};
use crate::services::court_filing::mni_endpoints::{
    MniEnvironment, is_allowlisted_endpoint, is_allowlisted_homologation_endpoint, pje_mni_homologation_enabled,
};
use crate::services::court_filing::mni_reply::{salvage_from_http_bytes_or, salvage_from_raw_bytes_or};
use crate::services::court_filing::mni_schema::{MNI_SOAP_ACTION, parse_entregar_manifestacao_http_reply};
use crate::services::court_filing::pje_mni::{
    MniClientAuth, MniResponse, MniTransport, MniTransportError, pje_mni_enabled,
};

pub const MAX_MNI_RESPONSE_BYTES: usize = 10 * 1024 * 1024;
const CONNECT_TIMEOUT_MS: i64 = 10_000;
const REQUEST_TIMEOUT_MS: i64 = 60_000;

/// Offline loopback TLS test configuration for `LiveMniTransport::for_loopback_tls_test` (#457).
/// Keeps full TLS verification ON by trusting only the caller-supplied ephemeral CA certificate.
pub struct LoopbackTlsTestConfig {
    pub allowed_endpoint: String,
    pub ca_cert_pem: Option<Vec<u8>>,
    pub max_response_bytes: usize,
    pub connect_timeout_ms: i64,
    pub request_timeout_ms: i64,
}

/// Config-gated live MNI 2.2.2 HTTPS transport (`PJE_MNI_ENABLED=false` by default).
pub struct LiveMniTransport {
    cert_provider: Arc<dyn MniCertificateProvider>,
    max_response_bytes: usize,
    environment: MniEnvironment,
    test_allowed_endpoint: Option<String>,
    allow_loopback_http: bool,
    extra_ca_pem: Option<Vec<u8>>,
    connect_timeout_ms: i64,
    request_timeout_ms: i64,
}

impl Default for LiveMniTransport {
    fn default() -> Self {
        Self::new(Arc::new(IcpBrasilA1CertificateProvider))
    }
}

impl LiveMniTransport {
    pub fn new(cert_provider: Arc<dyn MniCertificateProvider>) -> Self {
        Self {
            cert_provider,
            max_response_bytes: MAX_MNI_RESPONSE_BYTES,
            environment: MniEnvironment::Production,
            test_allowed_endpoint: None,
            allow_loopback_http: false,
            extra_ca_pem: None,
            connect_timeout_ms: CONNECT_TIMEOUT_MS,
            request_timeout_ms: REQUEST_TIMEOUT_MS,
        }
    }

    /// Transport strictly bound to `PJE_MNI_HOMOLOGATION_ENABLED` and `PJE_MNI_HOMOLOGATION_ENDPOINTS`.
    /// Never accepts any production endpoint URL (#457).
    pub fn for_homologation(cert_provider: Arc<dyn MniCertificateProvider>) -> Self {
        Self {
            cert_provider,
            max_response_bytes: MAX_MNI_RESPONSE_BYTES,
            environment: MniEnvironment::Homologation,
            test_allowed_endpoint: None,
            allow_loopback_http: false,
            extra_ca_pem: None,
            connect_timeout_ms: CONNECT_TIMEOUT_MS,
            request_timeout_ms: REQUEST_TIMEOUT_MS,
        }
    }

    /// Constructs a `LiveMniTransport` pinned to one explicit HTTPS mock endpoint for offline
    /// tests using `laravel::http::client::fake()` (still enforces HTTPS, no redirects, and caps).
    pub fn for_mock_https_test(
        allowed_endpoint: impl Into<String>,
        cert_provider: Arc<dyn MniCertificateProvider>,
        max_response_bytes: usize,
    ) -> Self {
        Self {
            cert_provider,
            max_response_bytes: max_response_bytes.max(1),
            environment: MniEnvironment::Production,
            test_allowed_endpoint: Some(allowed_endpoint.into()),
            allow_loopback_http: false,
            extra_ca_pem: None,
            connect_timeout_ms: CONNECT_TIMEOUT_MS,
            request_timeout_ms: REQUEST_TIMEOUT_MS,
        }
    }

    /// Constructs a `LiveMniTransport` pinned strictly to a `http://127.0.0.1:<port>/...` local
    /// test listener to exercise real TCP stream interruption and size-cap salvage without touching
    /// any external network.
    pub fn for_loopback_http_test(
        allowed_endpoint: impl Into<String>,
        cert_provider: Arc<dyn MniCertificateProvider>,
        max_response_bytes: usize,
    ) -> Self {
        let ep = allowed_endpoint.into();
        assert!(ep.starts_with("http://127.0.0.1:"), "loopback test endpoint only");
        Self {
            cert_provider,
            max_response_bytes: max_response_bytes.max(1),
            environment: MniEnvironment::Production,
            test_allowed_endpoint: Some(ep),
            allow_loopback_http: true,
            extra_ca_pem: None,
            connect_timeout_ms: CONNECT_TIMEOUT_MS,
            request_timeout_ms: REQUEST_TIMEOUT_MS,
        }
    }

    /// Constructs a `LiveMniTransport` pinned strictly to a `https://127.0.0.1:<port>/...` local
    /// TLS server with full certificate verification ON (using the test CA) and no redirects (#457).
    pub fn for_loopback_tls_test(
        config: LoopbackTlsTestConfig,
        cert_provider: Arc<dyn MniCertificateProvider>,
    ) -> Self {
        assert!(
            config.allowed_endpoint.starts_with("https://127.0.0.1:"),
            "loopback HTTPS test endpoint only"
        );
        Self {
            cert_provider,
            max_response_bytes: config.max_response_bytes.max(1),
            environment: MniEnvironment::Production,
            test_allowed_endpoint: Some(config.allowed_endpoint),
            allow_loopback_http: false,
            extra_ca_pem: config.ca_cert_pem,
            connect_timeout_ms: config.connect_timeout_ms.max(50),
            request_timeout_ms: config.request_timeout_ms.max(50),
        }
    }

    fn check_endpoint_allowed(&self, endpoint: &str) -> Result<(), MniTransportError> {
        let scheme_ok =
            endpoint.starts_with("https://") || (self.allow_loopback_http && endpoint.starts_with("http://127.0.0.1:"));
        if !scheme_ok {
            return Err(MniTransportError::PreSend {
                code: "insecure_court_endpoint",
                retryable: false,
            });
        }
        if let Some(allowed) = &self.test_allowed_endpoint {
            return check_test_endpoint(endpoint, allowed);
        }
        check_environment_endpoint(self.environment, endpoint)
    }

    async fn build_http_client(&self, client_auth: MniClientAuth) -> Result<Client, MniTransportError> {
        let identity = self.prepare_identity(client_auth).await?;
        let extra_ca = match &self.extra_ca_pem {
            Some(pem) => Some(
                reqwest::Certificate::from_pem(pem).map_err(|_| MniTransportError::PreSend {
                    code: "invalid_tls_ca",
                    retryable: false,
                })?,
            ),
            None => None,
        };
        let https_only = !self.allow_loopback_http;
        let client = Client::new()
            .connect_timeout(self.connect_timeout_ms.milliseconds())
            .timeout(self.request_timeout_ms.milliseconds())
            .configure_transport(move |builder| {
                let mut b = builder
                    .https_only(https_only)
                    .redirect(reqwest::redirect::Policy::none());
                if let Some(ca) = extra_ca.clone() {
                    b = b.add_root_certificate(ca);
                }
                match identity.clone() {
                    Some(id) => b.identity(id),
                    None => b,
                }
            });
        Ok(client)
    }

    async fn prepare_identity(
        &self,
        client_auth: MniClientAuth,
    ) -> Result<Option<reqwest::Identity>, MniTransportError> {
        let MniClientAuth::A1Pfx { pfx, pin } = client_auth else {
            return Err(MniTransportError::PreSend {
                code: "cloud_a3_unconfigured",
                retryable: false,
            });
        };
        self.cert_provider
            .prepare_mtls_identity(&pfx, &pin)
            .await
            .map_err(|code| MniTransportError::PreSend { code, retryable: false })
    }

    async fn execute_request(
        &self,
        endpoint: &str,
        soap_xml: &SecretBytes,
        client_auth: MniClientAuth,
    ) -> Result<MniResponse, MniTransportError> {
        self.check_endpoint_allowed(endpoint)?;
        let http = self.build_http_client(client_auth).await?;
        let response = http
            .post(endpoint)
            .redact_url()
            .header("SOAPAction", MNI_SOAP_ACTION)
            .body(soap_xml.as_slice().to_vec(), "text/xml; charset=utf-8")
            .stream()
            .await
            .map_err(map_send_http_error)?;
        handle_streamed_response(response, self.max_response_bytes).await
    }
}

impl MniTransport for LiveMniTransport {
    fn send_manifestacao<'a>(
        &'a self,
        endpoint: &'a str,
        soap_xml: &'a SecretBytes,
        client_auth: MniClientAuth,
    ) -> BoxFuture<'a, Result<MniResponse, MniTransportError>> {
        Box::pin(self.execute_request(endpoint, soap_xml, client_auth))
    }
}

fn check_test_endpoint(endpoint: &str, allowed: &str) -> Result<(), MniTransportError> {
    if endpoint == allowed {
        return Ok(());
    }
    Err(MniTransportError::PreSend {
        code: "unverified_court_endpoint",
        retryable: false,
    })
}

fn check_environment_endpoint(environment: MniEnvironment, endpoint: &str) -> Result<(), MniTransportError> {
    match environment {
        MniEnvironment::Production if !pje_mni_enabled() => Err(MniTransportError::Disabled),
        MniEnvironment::Production if !is_allowlisted_endpoint(endpoint) => Err(MniTransportError::PreSend {
            code: "unverified_court_endpoint",
            retryable: false,
        }),
        MniEnvironment::Homologation if !pje_mni_homologation_enabled() => Err(MniTransportError::Disabled),
        MniEnvironment::Homologation if !is_allowlisted_homologation_endpoint(endpoint) => {
            Err(MniTransportError::PreSend {
                code: "unverified_homologation_endpoint",
                retryable: false,
            })
        }
        _ => Ok(()),
    }
}

async fn handle_streamed_response(
    response: StreamedResponse,
    max_bytes: usize,
) -> Result<MniResponse, MniTransportError> {
    let status = response.status().as_u16();
    let content_type = response.header("content-type").map(str::to_string);
    let content_encoding = response.header("content-encoding").map(str::to_string);
    if matches!(status, 300..=399 | 403) {
        return Err(MniTransportError::CaptchaOrBlock);
    }
    if status == 429 {
        return Err(MniTransportError::RateLimited);
    }
    if status == 401 {
        return Err(MniTransportError::Fault("mni_auth_rejected"));
    }
    let raw_body = match read_capped_body(response, max_bytes).await {
        Ok(bytes) => bytes,
        Err((err, partial)) => {
            let code = read_error_code(&err);
            return Err(salvage_from_http_bytes_or(content_type.as_deref(), &partial, code, err));
        }
    };
    let body = maybe_decompress_gzip(content_encoding.as_deref(), raw_body, max_bytes)?;
    if status >= 500 {
        return Err(classify_non_2xx_body(
            content_type.as_deref(),
            &body,
            "mni_http_server_error",
        ));
    }
    if !(200..300).contains(&status) {
        return Err(classify_non_2xx_body(
            content_type.as_deref(),
            &body,
            "mni_http_client_error",
        ));
    }
    parse_entregar_manifestacao_http_reply(content_type.as_deref(), &body)
}

fn maybe_decompress_gzip(
    content_encoding: Option<&str>,
    raw_body: Vec<u8>,
    max_bytes: usize,
) -> Result<Vec<u8>, MniTransportError> {
    let is_gzip = content_encoding.is_some_and(|enc| enc.split(',').any(|p| p.trim().eq_ignore_ascii_case("gzip")));
    if !is_gzip {
        return Ok(raw_body);
    }
    let mut decoder = GzDecoder::new(raw_body.as_slice()).take((max_bytes as u64).saturating_add(1));
    let mut out = Vec::new();
    let read_res = decoder.read_to_end(&mut out);
    if out.len() > max_bytes {
        out.truncate(max_bytes);
        return Err(salvage_from_raw_bytes_or(
            &out,
            "court_reply_too_large",
            MniTransportError::ResponseTooLarge,
        ));
    }
    if read_res.is_err() {
        return Err(salvage_from_raw_bytes_or(
            &out,
            "unreadable_court_reply",
            MniTransportError::UnreadableReply,
        ));
    }
    Ok(out)
}

fn read_error_code(err: &MniTransportError) -> &'static str {
    match err {
        MniTransportError::ResponseTooLarge => "court_reply_too_large",
        MniTransportError::TimeoutAfterSubmit => "timeout_after_submit",
        _ => "connection_lost_after_submit",
    }
}

fn classify_non_2xx_body(content_type: Option<&str>, body: &[u8], default_code: &'static str) -> MniTransportError {
    match parse_entregar_manifestacao_http_reply(content_type, body) {
        Ok(resp) => MniTransportError::HandoffWithProtocol {
            code: default_code,
            protocol_number: resp.protocol_number,
            protocol_unconfirmed: true,
            secondary_protocol: None,
            court_message: None,
        },
        Err(MniTransportError::HandoffWithProtocol {
            code,
            protocol_number,
            secondary_protocol,
            court_message,
            ..
        }) => MniTransportError::HandoffWithProtocol {
            code,
            protocol_number,
            protocol_unconfirmed: true,
            secondary_protocol,
            court_message,
        },
        Err(
            err @ (MniTransportError::Fault(_)
            | MniTransportError::FaultWithMessage { .. }
            | MniTransportError::CaptchaOrBlock),
        ) => err,
        Err(_) => MniTransportError::Fault(default_code),
    }
}

async fn read_capped_body(
    response: StreamedResponse,
    max_bytes: usize,
) -> Result<Vec<u8>, (MniTransportError, Vec<u8>)> {
    let mut chunks = response.chunks();
    let mut out = Vec::new();
    loop {
        match chunks.try_next().await {
            Ok(Some(chunk)) => append_capped_chunk(&mut out, &chunk, max_bytes)?,
            Ok(None) => return Ok(out),
            Err(err) => return Err((map_body_http_error(err), out)),
        }
    }
}

fn append_capped_chunk(out: &mut Vec<u8>, chunk: &[u8], max_bytes: usize) -> Result<(), (MniTransportError, Vec<u8>)> {
    if out.len().saturating_add(chunk.len()) > max_bytes {
        let take = max_bytes.saturating_sub(out.len());
        out.extend_from_slice(&chunk[..take]);
        return Err((MniTransportError::ResponseTooLarge, std::mem::take(out)));
    }
    out.extend_from_slice(chunk);
    Ok(())
}

/// Maps request-send failures. ONLY errors guaranteed to happen in the connector phase before any
/// HTTP request byte left (DNS, TCP connect refused/timeout, TLS handshake) return `PreSend`
/// (`retryable = true`); all other errors become `handoff_required` (`TimeoutAfterSubmit` / `ConnectionLost`).
fn map_send_http_error(err: HttpError) -> MniTransportError {
    match err {
        HttpError::Invalid(_) => MniTransportError::PreSend {
            code: "mni_invalid_request",
            retryable: false,
        },
        HttpError::Connection(conn) => classify_connect_or_post_send(&conn),
        other => map_body_http_error(other),
    }
}

fn classify_connect_or_post_send(conn: &laravel::http::client::ConnectionError) -> MniTransportError {
    if let Some(code) = detect_certain_pre_send_connect_error(conn) {
        return MniTransportError::PreSend { code, retryable: true };
    }
    if conn.is_timeout() {
        return MniTransportError::TimeoutAfterSubmit;
    }
    MniTransportError::ConnectionLost
}

fn detect_certain_pre_send_connect_error(conn: &laravel::http::client::ConnectionError) -> Option<&'static str> {
    let req_err = conn.source()?.downcast_ref::<reqwest::Error>()?;
    if !req_err.is_connect() {
        return None;
    }
    if req_err.is_dns() {
        return Some("court_dns_failed");
    }
    if has_tls_cause(req_err) {
        return Some("court_tls_handshake_failed");
    }
    Some("court_connection_failed")
}

fn has_tls_cause(err: &(dyn StdError + 'static)) -> bool {
    let mut current: Option<&(dyn StdError + 'static)> = Some(err);
    while let Some(cause) = current {
        let lower = cause.to_string().to_ascii_lowercase();
        if lower.contains("tls")
            || lower.contains("certificate")
            || lower.contains("handshake")
            || lower.contains("fatal alert")
        {
            return true;
        }
        current = cause.source();
    }
    false
}

/// Maps errors raised while streaming response headers/body: the request has already left, so
/// these NEVER return `PreSend`.
fn map_body_http_error(err: HttpError) -> MniTransportError {
    match err {
        HttpError::Connection(conn) if conn.is_timeout() => MniTransportError::TimeoutAfterSubmit,
        HttpError::Connection(_) => MniTransportError::ConnectionLost,
        HttpError::Status(resp) => match resp.status().as_u16() {
            300..=399 | 403 => MniTransportError::CaptchaOrBlock,
            429 => MniTransportError::RateLimited,
            _ => MniTransportError::Fault("mni_http_error"),
        },
        HttpError::Decode(_) => MniTransportError::UnreadableReply,
        _ => MniTransportError::ConnectionLost,
    }
}
