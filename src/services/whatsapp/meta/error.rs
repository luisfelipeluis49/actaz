use std::fmt;

/// Buffers chunks into `out` up to `max_bytes`, aborting immediately if exceeded.
pub fn push_capped_chunk(out: &mut Vec<u8>, chunk: &[u8], max_bytes: usize, status: u16) -> Result<(), WhatsappError> {
    if out.len().saturating_add(chunk.len()) > max_bytes {
        return Err(WhatsappError {
            kind: WhatsappErrorKind::ApiError {
                status,
                code: None,
                message: "Media exceeds maximum allowed size".to_string(),
            },
        });
    }
    out.extend_from_slice(chunk);
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WhatsappErrorKind {
    RateLimited {
        code: i64,
        retry_after_secs: u64,
    },
    WindowExpired {
        code: i64,
    },
    InvalidToken {
        code: i64,
    },
    Undeliverable {
        code: i64,
    },
    NetworkDisabled,
    Transport,
    ApiError {
        status: u16,
        code: Option<i64>,
        message: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WhatsappError {
    pub kind: WhatsappErrorKind,
}

impl WhatsappError {
    pub fn from_graph_error(status: u16, code: Option<i64>, message: String) -> Self {
        let kind = match code {
            Some(130429) => WhatsappErrorKind::RateLimited {
                code: 130429,
                retry_after_secs: 5,
            },
            Some(131056) => WhatsappErrorKind::RateLimited {
                code: 131056,
                retry_after_secs: 15,
            },
            Some(131047) => WhatsappErrorKind::WindowExpired { code: 131047 },
            Some(190) => WhatsappErrorKind::InvalidToken { code: 190 },
            Some(131026) => WhatsappErrorKind::Undeliverable { code: 131026 },
            _ if status == 429 => WhatsappErrorKind::RateLimited {
                code: code.unwrap_or(429),
                retry_after_secs: 10,
            },
            _ => WhatsappErrorKind::ApiError { status, code, message },
        };
        Self { kind }
    }

    pub fn is_retryable(&self) -> bool {
        matches!(
            self.kind,
            WhatsappErrorKind::RateLimited { .. } | WhatsappErrorKind::Transport
        )
    }

    pub fn backoff_seconds(&self, attempt: u32) -> u64 {
        match self.kind {
            WhatsappErrorKind::RateLimited { retry_after_secs, .. } => {
                retry_after_secs.saturating_mul(1_u64 << attempt.min(5))
            }
            WhatsappErrorKind::Transport => 5_u64.saturating_mul(1_u64 << attempt.min(4)),
            _ => 0,
        }
    }

    pub fn code_label(&self) -> &'static str {
        match self.kind {
            WhatsappErrorKind::RateLimited { code: 130429, .. } => "130429",
            WhatsappErrorKind::RateLimited { code: 131056, .. } => "131056",
            WhatsappErrorKind::RateLimited { .. } => "429",
            WhatsappErrorKind::WindowExpired { .. } => "131047",
            WhatsappErrorKind::InvalidToken { .. } => "190",
            WhatsappErrorKind::Undeliverable { .. } => "131026",
            WhatsappErrorKind::NetworkDisabled => "network_disabled",
            WhatsappErrorKind::Transport => "transport",
            WhatsappErrorKind::ApiError { .. } => "api_error",
        }
    }
}

impl fmt::Display for WhatsappError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.kind {
            WhatsappErrorKind::RateLimited { code, retry_after_secs } => {
                write!(f, "WhatsApp rate limit ({code}); retry after {retry_after_secs}s")
            }
            WhatsappErrorKind::WindowExpired { code } => {
                write!(f, "WhatsApp 24h customer service window expired ({code})")
            }
            WhatsappErrorKind::InvalidToken { code } => {
                write!(f, "WhatsApp access token invalid or expired ({code})")
            }
            WhatsappErrorKind::Undeliverable { code } => {
                write!(f, "WhatsApp message undeliverable ({code})")
            }
            WhatsappErrorKind::NetworkDisabled => {
                write!(f, "WhatsApp network transport is disabled in testing")
            }
            WhatsappErrorKind::Transport => write!(f, "WhatsApp HTTP transport error"),
            WhatsappErrorKind::ApiError { status, code, message } => {
                write!(f, "WhatsApp Graph API error {status} ({code:?}): {message}")
            }
        }
    }
}

impl std::error::Error for WhatsappError {}
