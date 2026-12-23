//! Mutual-TLS client and bounded reply reading shared by the NFS-e providers (#439, ADR 0086).

use std::time::Duration;

use laravel::http::client::reqwest;

use crate::services::certificates::{LoadedA1Certificate, mtls_client_builder};

use super::provider::NfseTransportError;

/// Largest reply accepted from a tax authority (2 MiB, L1).
pub const MAX_REPLY_BYTES: usize = 2 * 1024 * 1024;

/// Client presenting the firm's certificate. `extra_root_ca_der` is only used by loopback tests.
pub(super) fn build_mtls_client(
    cert: &LoadedA1Certificate,
    timeout: Duration,
    extra_root_ca_der: Option<&[u8]>,
) -> Result<reqwest::Client, NfseTransportError> {
    let mut builder = mtls_client_builder(cert, timeout).map_err(|err| NfseTransportError::Config(err.to_string()))?;
    if let Some(ca_der) = extra_root_ca_der {
        let ca = reqwest::Certificate::from_der(ca_der)
            .map_err(|_| NfseTransportError::Config("invalid test root CA".to_owned()))?;
        builder = builder.add_root_certificate(ca);
    }
    builder
        .build()
        .map_err(|_| NfseTransportError::Config("failed to build mTLS HTTP client".to_owned()))
}

pub(super) fn map_reqwest_err(err: reqwest::Error) -> NfseTransportError {
    if err.is_timeout() {
        NfseTransportError::Timeout
    } else {
        NfseTransportError::Ambiguous("transport failure".to_owned())
    }
}

pub(super) async fn read_bounded_body(mut resp: reqwest::Response) -> Result<Vec<u8>, NfseTransportError> {
    let mut buf = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(map_reqwest_err)? {
        if buf.len().saturating_add(chunk.len()) > MAX_REPLY_BYTES {
            return Err(NfseTransportError::Ambiguous("response exceeds size limit".to_owned()));
        }
        buf.extend_from_slice(&chunk);
    }
    Ok(buf)
}
