//! The two ways to talk to the city, kept apart by type.
//!
//! The test operation runs on the same address as the real ones, so a wrong operation name would create a
//! real note. `TestChannel` therefore has one method, which validates a lot and creates nothing, and
//! `RealChannel` never exists for `Homologacao`.

use std::time::Duration;

use crate::services::certificates::LoadedA1Certificate;
use crate::services::nfse::provider::{NfseEnvironment, NfseTransportError};
use crate::services::nfse::wire::{build_mtls_client, map_reqwest_err, read_bounded_body};

use super::release::ReleasePermit;
use super::replies::{CancellationReply, LookupReply, LotReply};
use super::soap;

/// Lookup, sending and reading the note back must all fit in the 120 s after which a document counts as stale.
pub(super) const REQUEST_TIMEOUT: Duration = Duration::from_secs(25);

#[derive(Clone, Copy)]
enum Operation {
    ValidateLot,
    IssueLot,
    FindNotes,
    CancelNote,
}

impl Operation {
    const fn action(self) -> &'static str {
        match self {
            Self::ValidateLot => "http://www.prefeitura.sp.gov.br/nfe/ws/testeenvio",
            Self::IssueLot => "http://www.prefeitura.sp.gov.br/nfe/ws/envioLoteRPS",
            Self::FindNotes => "http://www.prefeitura.sp.gov.br/nfe/ws/consultaNFe",
            Self::CancelNote => "http://www.prefeitura.sp.gov.br/nfe/ws/cancelamentoNFe",
        }
    }

    const fn request_element(self) -> &'static str {
        match self {
            Self::ValidateLot => "TesteEnvioLoteRPSRequest",
            Self::IssueLot => "EnvioLoteRPSRequest",
            Self::FindNotes => "ConsultaNFeRequest",
            Self::CancelNote => "CancelamentoNFeRequest",
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct Endpoint {
    pub(super) url: String,
    pub(super) extra_root_ca_der: Option<Vec<u8>>,
    pub(super) timeout: Duration,
}

pub(super) enum Channel<'a> {
    Test(TestChannel<'a>),
    Real(RealChannel<'a>),
}

pub(super) struct TestChannel<'a>(&'a Endpoint);

pub(super) struct RealChannel<'a>(&'a Endpoint);

impl Endpoint {
    /// The only place that opens a channel.
    pub(super) fn channel(&self, environment: NfseEnvironment) -> Channel<'_> {
        match environment {
            NfseEnvironment::Homologacao => Channel::Test(TestChannel(self)),
            NfseEnvironment::Producao => Channel::Real(RealChannel(self)),
        }
    }

    async fn call(
        &self,
        cert: &LoadedA1Certificate,
        operation: Operation,
        message: &str,
    ) -> Result<String, NfseTransportError> {
        let client = build_mtls_client(cert, self.timeout, self.extra_root_ca_der.as_deref())?;
        let resp = client
            .post(&self.url)
            .header("content-type", soap::content_type(operation.action()))
            .body(soap::envelope(operation.request_element(), message))
            .send()
            .await
            .map_err(map_reqwest_err)?;
        let status = resp.status();
        if !status.is_success() {
            return Err(NfseTransportError::Ambiguous(format!("HTTP {}", status.as_u16())));
        }
        soap::reply_message(read_bounded_body(resp).await?)
    }
}

impl TestChannel<'_> {
    /// `TesteEnvioLoteRPS`: the city checks the lot and creates no note.
    pub(super) async fn validate_lot(
        &self,
        cert: &LoadedA1Certificate,
        signed_lot: &str,
    ) -> Result<LotReply, NfseTransportError> {
        LotReply::parse(self.0.call(cert, Operation::ValidateLot, signed_lot).await?)
    }
}

impl RealChannel<'_> {
    pub(super) async fn issue_lot(
        &self,
        _permit: &ReleasePermit,
        cert: &LoadedA1Certificate,
        signed_lot: &str,
    ) -> Result<LotReply, NfseTransportError> {
        LotReply::parse(self.0.call(cert, Operation::IssueLot, signed_lot).await?)
    }

    pub(super) async fn cancel_note(
        &self,
        _permit: &ReleasePermit,
        cert: &LoadedA1Certificate,
        signed_request: &str,
    ) -> Result<CancellationReply, NfseTransportError> {
        CancellationReply::parse(&self.0.call(cert, Operation::CancelNote, signed_request).await?)
    }

    pub(super) async fn find_notes(
        &self,
        _permit: &ReleasePermit,
        cert: &LoadedA1Certificate,
        signed_lookup: &str,
    ) -> Result<LookupReply, NfseTransportError> {
        LookupReply::parse(&self.0.call(cert, Operation::FindNotes, signed_lookup).await?)
    }
}
