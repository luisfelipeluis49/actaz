//! What a PJe MNI send needs and answers: client authentication, the two-step transport, its errors and
//! the offline double (#359, #436, #457, ADR 0079).

use std::fmt;
use std::sync::Mutex;

use laravel::time::Timestamp;

use crate::services::court_filing::credentials::SecretBytes;
use crate::services::court_filing::{BoxFuture, CourtFilerError};

pub enum MniClientAuth {
    CloudA3Signature { provider: String, signature_b64: String },
    A1Pfx { pfx: SecretBytes, pin: SecretBytes },
}

impl MniClientAuth {
    pub fn kind_label(&self) -> &'static str {
        match self {
            Self::CloudA3Signature { .. } => "cloud_a3",
            Self::A1Pfx { .. } => "a1_pfx",
        }
    }
}

impl fmt::Debug for MniClientAuth {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CloudA3Signature { provider, .. } => f
                .debug_struct("MniClientAuth::CloudA3Signature")
                .field("provider", provider)
                .field("signature_b64", &"[REDACTED]")
                .finish(),
            Self::A1Pfx { .. } => f.write_str("MniClientAuth::A1Pfx([REDACTED])"),
        }
    }
}

#[derive(Clone, Debug)]
pub struct MniResponse {
    pub protocol_number: String,
    pub filed_at: Timestamp,
    pub receipt_pdf: Vec<u8>,
    pub external_reference: Option<String>,
    pub evidence_screenshots: Vec<Vec<u8>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MniTransportError {
    /// Error that certainly occurred before any request bytes left for the court.
    PreSend { code: &'static str, retryable: bool },
    /// Remote CAPTCHA, WAF block, HTTP 3xx/403, or unexpected second factor: never solved or retried.
    CaptchaOrBlock,
    /// Remote tribunal rate limit (HTTP 429): never retried automatically.
    RateLimited,
    /// Timeout after the request may have left: unclear whether the court received it.
    TimeoutAfterSubmit,
    /// Network connection dropped after the request may have left.
    ConnectionLost,
    /// Reply arrived but could not be parsed as valid MNI 2.2.2 XML or valid receipt PDF.
    UnreadableReply,
    /// Reply exceeded the configured response size cap.
    ResponseTooLarge,
    /// Reply reported success without a protocol number (unclear result).
    MissingProtocolNumber,
    /// SOAP Fault, HTTP 5xx, or court rejection after sending: may mean the court processed the act.
    Fault(&'static str),
    /// Court rejection or fault carrying a sanitized, length-capped `<mensagem>` from the court (#457).
    FaultWithMessage { code: &'static str, court_message: String },
    /// Any unclear/error reply that still carried a readable protocol number from the court (#457).
    HandoffWithProtocol {
        code: &'static str,
        protocol_number: String,
        protocol_unconfirmed: bool,
        secondary_protocol: Option<String>,
        court_message: Option<String>,
        /// The court's date and time for `protocol_number`, when the answer had a readable one.
        filed_at: Option<Timestamp>,
    },
    /// Channel disabled before sending.
    Disabled,
}

/// A send in two steps, so the caller can check the certificate again after everything that waits.
pub trait MniTransport: Send + Sync {
    /// Checks the address and opens the certificate. Nothing leaves the server here.
    fn prepare<'a>(
        &'a self,
        endpoint: &'a str,
        client_auth: MniClientAuth,
    ) -> BoxFuture<'a, Result<Box<dyn PreparedMniSend + 'a>, MniTransportError>>;

    /// Both steps at once, for a caller with nothing to check in between.
    fn send_manifestacao<'a>(
        &'a self,
        endpoint: &'a str,
        soap_xml: &'a SecretBytes,
        client_auth: MniClientAuth,
    ) -> BoxFuture<'a, Result<MniResponse, MniTransportError>> {
        Box::pin(async move { self.prepare(endpoint, client_auth).await?.send(soap_xml).await })
    }
}

/// A connection to one court, ready to be used once.
pub trait PreparedMniSend: Send {
    fn send<'a>(self: Box<Self>, soap_xml: &'a SecretBytes) -> BoxFuture<'a, Result<MniResponse, MniTransportError>>
    where
        Self: 'a;
}

#[derive(Clone, Debug)]
pub struct RecordedMniCall {
    pub endpoint: String,
    pub soap_xml: String,
    pub auth_kind: &'static str,
}

#[derive(Clone)]
enum FakeMniOutcome {
    Accepted(MniResponse),
    Error(MniTransportError),
}

/// Deterministic offline test double for `MniTransport`. Never reaches the network.
pub struct FakeMniTransport {
    outcome: FakeMniOutcome,
    calls: Mutex<Vec<RecordedMniCall>>,
}

impl FakeMniTransport {
    pub fn accept(response: MniResponse) -> Self {
        Self {
            outcome: FakeMniOutcome::Accepted(response),
            calls: Mutex::new(Vec::new()),
        }
    }

    pub fn fail(err: MniTransportError) -> Self {
        Self {
            outcome: FakeMniOutcome::Error(err),
            calls: Mutex::new(Vec::new()),
        }
    }

    pub fn recorded_calls(&self) -> Vec<RecordedMniCall> {
        self.calls.lock().expect("fake mni transport lock").clone()
    }
}

impl MniTransport for FakeMniTransport {
    fn prepare<'a>(
        &'a self,
        endpoint: &'a str,
        client_auth: MniClientAuth,
    ) -> BoxFuture<'a, Result<Box<dyn PreparedMniSend + 'a>, MniTransportError>> {
        let auth_kind = client_auth.kind_label();
        Box::pin(async move {
            Ok(Box::new(FakePreparedSend {
                transport: self,
                endpoint,
                auth_kind,
            }) as Box<dyn PreparedMniSend + 'a>)
        })
    }
}

struct FakePreparedSend<'t> {
    transport: &'t FakeMniTransport,
    endpoint: &'t str,
    auth_kind: &'static str,
}

impl PreparedMniSend for FakePreparedSend<'_> {
    fn send<'a>(self: Box<Self>, soap_xml: &'a SecretBytes) -> BoxFuture<'a, Result<MniResponse, MniTransportError>>
    where
        Self: 'a,
    {
        Box::pin(async move {
            let record = RecordedMniCall {
                endpoint: self.endpoint.to_string(),
                soap_xml: soap_xml.as_str().unwrap_or_default().to_string(),
                auth_kind: self.auth_kind,
            };
            self.transport
                .calls
                .lock()
                .expect("fake mni transport lock")
                .push(record);
            match self.transport.outcome.clone() {
                FakeMniOutcome::Accepted(resp) => Ok(resp),
                FakeMniOutcome::Error(err) => Err(err),
            }
        })
    }
}

/// Maps transport failures to `CourtFilerError`.
///
/// Safety rule (#436, #457, ADR 0079 §3.5): anything unclear after the request may have left
/// (timeout, lost connection, unreadable/oversized reply, missing protocol, SOAP fault, block)
/// MUST become `handoff_required` with `retryable = false`, never a retry, and MUST preserve
/// any readable protocol number from the court reply.
pub fn map_transport_error(err: MniTransportError) -> CourtFilerError {
    match err {
        MniTransportError::PreSend { code, retryable } => CourtFilerError::failure(code, retryable),
        MniTransportError::Disabled => CourtFilerError::validation("channel_disabled"),
        MniTransportError::CaptchaOrBlock => CourtFilerError::handoff("captcha_or_block"),
        MniTransportError::RateLimited => CourtFilerError::handoff("court_rate_limited"),
        MniTransportError::TimeoutAfterSubmit => CourtFilerError::handoff("timeout_after_submit"),
        MniTransportError::ConnectionLost => CourtFilerError::handoff("connection_lost_after_submit"),
        MniTransportError::UnreadableReply => CourtFilerError::handoff("unreadable_court_reply"),
        MniTransportError::ResponseTooLarge => CourtFilerError::handoff("court_reply_too_large"),
        MniTransportError::MissingProtocolNumber => CourtFilerError::handoff("missing_protocol_number"),
        MniTransportError::Fault(code) => CourtFilerError::handoff(code),
        MniTransportError::FaultWithMessage { code, court_message } => {
            CourtFilerError::handoff(code).with_court_message(Some(court_message))
        }
        MniTransportError::HandoffWithProtocol {
            code,
            protocol_number,
            protocol_unconfirmed,
            secondary_protocol,
            court_message,
            filed_at,
        } => CourtFilerError::handoff_with_protocol(code, protocol_number, protocol_unconfirmed, secondary_protocol)
            .with_court_message(court_message)
            .with_filed_at(filed_at),
    }
}
