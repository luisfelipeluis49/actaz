mod client;
mod error;
mod transport;

pub use client::{MetaWhatsappClient, verify_phone_number_ownership};
pub use error::{WhatsappError, WhatsappErrorKind, push_capped_chunk};
pub use transport::{NoNetworkWhatsappTransport, ReqwestWhatsappTransport, TransportResponse, WhatsappTransport};

const DEFAULT_TIMEOUT_SECS: u64 = 15;
pub const MAX_MEDIA_BYTES: usize = 16 * 1024 * 1024;
