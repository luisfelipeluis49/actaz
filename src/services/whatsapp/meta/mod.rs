mod client;
mod error;
mod transport;

pub use client::{MetaWhatsappClient, verify_phone_number_ownership};
pub use error::{WhatsappError, WhatsappErrorKind, push_capped_chunk};
pub use transport::{
    NoNetworkWhatsappTransport, ReqwestWhatsappTransport, TransportResponse, WhatsappTransport,
    validate_media_download_url, validate_media_redirect,
};

const DEFAULT_TIMEOUT_SECS: u64 = 15;
pub const MAX_MEDIA_BYTES: usize = crate::services::vault::MAX_DOCUMENT_BYTES;
pub const MAX_REDIRECT_HOPS: usize = 3;
