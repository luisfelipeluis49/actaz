mod check;
mod client;
mod error;
mod register;
mod ssrf;
mod transport;

pub use check::{CheckFailure, CheckReport, CheckTarget, PhoneNumberSeen, check_at_meta};
pub use client::{MetaWhatsappClient, validate_media_id};
pub use error::{WhatsappError, WhatsappErrorKind, push_capped_chunk};
pub use register::{Pin, RegisterRefusal, Wait, WaitUnit, register_at_meta};
pub use ssrf::{
    is_allowed_meta_media_host, is_blocked_ip, validate_media_download_url, validate_media_redirect,
    validate_meta_media_download_url,
};
pub use transport::{NoNetworkWhatsappTransport, ReqwestWhatsappTransport, TransportResponse, WhatsappTransport};

const DEFAULT_TIMEOUT_SECS: u64 = 15;
pub const MAX_MEDIA_BYTES: usize = crate::services::vault::MAX_DOCUMENT_BYTES;
pub const MAX_REDIRECT_HOPS: usize = 3;
