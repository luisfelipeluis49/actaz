//! Prefeitura de São Paulo NFS-e provider: layout v2, SOAP over mutual TLS (#439, ADR 0086).
//!
//! Built from the public manual v3.4.2 and the public schemas, and tested only against ActaZ's own
//! fixtures. In `Homologacao` it can only ask the city to validate a lot; real notes stay behind
//! `NFSE_PRODUCTION_RELEASED`.

mod address;
mod channel;
mod fixed_iss;
mod messages;
mod note;
mod note_xml;
mod printable;
pub mod refusals;
mod release;
mod replies;
pub mod rps_key;
mod rules;
mod service_day;
mod sha1_signer;
pub mod signature_text;
mod soap;
pub mod text;
mod texts;

use std::time::Duration;

use laravel::http::client::reqwest::Url;

use crate::services::certificates::LoadedA1Certificate;
use crate::services::pdf::Document;

use super::contract::{
    ClientQuestions, ComparedAmounts, EmissionCheck, ExpectedNoteIdentity, NoteDoubt, PreviewLine, PrintableSource,
    ProviderTexts, SettingsIssue, SplitAuthor, StateText,
};
use super::errors::PlainRejection;
use super::fee_split::FeeSplit;
use super::fixed_iss::{FixedIssLesson, LotAnswer};
use super::national_fields::{national_split, public_body_questions};
use super::note_answers::NoteQuestions;
use super::provider::{
    AuthorizedNote, BoxFuture, CancelNfseOutcome, CancelNfseRequest, EmitDpsOutcome, EmitDpsRequest,
    NfseEmissionPayload, NfseEnvironment, NfseProvider, NfseTransportError, QueryCancellationOutcome,
    QueryCancellationRequest, QueryDpsOutcome, QueryDpsRequest, TestModeCapability,
};
use super::settings::FirmNfseSettings;

use channel::{Channel, Endpoint, REQUEST_TIMEOUT, RealChannel, TestChannel};
use note::{CityNote, NoteStatus};
use release::{ReleaseGate, ReleasePermit};
use replies::{CityEvent, LotOutcome, note_seen, unclear};
use rps_key::RpsKey;

const CITY_URL: &str = "https://nfews.prefeitura.sp.gov.br/lotenfe.asmx";

#[derive(Clone, Debug)]
pub struct SaoPauloNfseProvider {
    endpoint: Endpoint,
    gate: ReleaseGate,
}

impl Default for SaoPauloNfseProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl SaoPauloNfseProvider {
    pub fn new() -> Self {
        Self::with_endpoint(CITY_URL.to_owned(), None)
    }

    /// Another address with the production barrier in place.
    pub fn with_endpoint(url: String, extra_root_ca_der: Option<Vec<u8>>) -> Self {
        Self {
            endpoint: Endpoint {
                url,
                extra_root_ca_der,
                timeout: REQUEST_TIMEOUT,
            },
            gate: ReleaseGate::Product,
        }
    }

    /// For tests of the real operations against a server on this machine. Returns `None` for any other
    /// address, so this constructor can never open the barrier for the city.
    pub fn released_for_loopback(url: &str, extra_root_ca_der: Vec<u8>, timeout: Duration) -> Option<Self> {
        let parsed = Url::parse(url).ok()?;
        if !matches!(parsed.host_str()?, "localhost" | "127.0.0.1" | "[::1]") {
            return None;
        }
        Some(Self {
            endpoint: Endpoint {
                url: url.to_owned(),
                extra_root_ca_der: Some(extra_root_ca_der),
                timeout,
            },
            gate: ReleaseGate::Loopback,
        })
    }

    async fn validate_only(
        &self,
        channel: TestChannel<'_>,
        request: &EmitDpsRequest<'_>,
    ) -> Result<EmitDpsOutcome, NfseTransportError> {
        let reply = channel.validate_lot(request.cert, request.signed_xml).await?;
        Ok(match reply.settle_validation()? {
            Ok(alerts) => EmitDpsOutcome::ValidatedOnly {
                summary: validation_summary(&alerts, &reply.note_numbers()),
                names_a_note: !reply.note_numbers().is_empty(),
                alerts: alerts.iter().map(|alert| alert.code.clone()).collect(),
                raw_xml: reply.raw_xml,
            },
            Err(refusal) => rejected(refusal),
        })
    }

    /// Looks the RPS up before sending: resending one the city already converted could make it cancel the
    /// earlier note and issue another (alert 217). After sending, the note itself is fetched, because the
    /// lot reply only carries its number.
    async fn issue_real_note(
        &self,
        channel: RealChannel<'_>,
        request: &EmitDpsRequest<'_>,
    ) -> Result<EmitDpsOutcome, NfseTransportError> {
        let permit = self.gate.permit()?;
        let key = RpsKey::from_document_id(request.dps_id)?;
        let cnpj = certificate_cnpj(request.cert)?;
        let earlier = find_by_rps(&channel, &permit, cnpj, &key, request.cert).await;
        if let Some(note) = earlier.map_err(before_sending)? {
            return Ok(EmitDpsOutcome::Authorized(note.into_authorized()));
        }
        let reply = channel.issue_lot(&permit, request.cert, request.signed_xml).await?;
        let number = match reply.settle_issue(&key)? {
            LotOutcome::Refused(refusal) => return Ok(rejected(refusal)),
            LotOutcome::Issued(number) => number,
        };
        let confirmed = match find_by_rps(&channel, &permit, cnpj, &key, request.cert).await {
            Ok(Some(note)) if note.number == number => Ok(note.into_authorized()),
            Ok(_) => Err(unclear("A consulta não devolveu esta nota.")),
            Err(error) => Err(error),
        };
        confirmed
            .map(EmitDpsOutcome::Authorized)
            .map_err(|error| issued_but_unconfirmed(number, &error))
    }

    /// The city confirms a cancellation in the note's own status, so an accepted request is always
    /// followed by a lookup.
    async fn cancel_real_note(
        &self,
        channel: RealChannel<'_>,
        request: &CancelNfseRequest<'_>,
    ) -> Result<CancelNfseOutcome, NfseTransportError> {
        let permit = self.gate.permit()?;
        let (key, number) = note_identity(request.dps_id, request.nfse_number)?;
        let message =
            messages::build_signed_cancellation(request.issuer_cnpj, key.registration(), number, request.cert)?;
        let reply = channel.cancel_note(&permit, request.cert, &message).await?;
        if let Some(refusal) = reply.settle()? {
            return Ok(CancelNfseOutcome::Rejected {
                code: refusal.code,
                message: refusal.text,
            });
        }
        let found = find_by_number(&channel, &permit, request.issuer_cnpj, &key, number, request.cert).await;
        let note = found.map_err(after_sending)?;
        match note.status {
            NoteStatus::Cancelled => Ok(CancelNfseOutcome::Cancelled { event_xml: note.xml }),
            NoteStatus::Normal | NoteStatus::Lost => Err(unclear(
                "A prefeitura aceitou o pedido, mas a nota ainda não consta como cancelada.",
            )),
        }
    }
}

/// The lookup before the sending did not settle: the lot itself was never sent. A note the city already has
/// for this RPS is no such stop, because closing the attempt could then lead to a second note.
fn before_sending(error: NfseTransportError) -> NfseTransportError {
    if error.seen_note().is_some() {
        return error;
    }
    NfseTransportError::NotSent(Box::new(error))
}

/// The city gave the number, so the note exists whatever became of the lookup after it.
fn issued_but_unconfirmed(number: u64, error: &NfseTransportError) -> NfseTransportError {
    let unconfirmed = format!("A prefeitura informou a nota nº {number}, mas a consulta ainda não a confirmou.");
    let message = error.seen_note().map_or(unconfirmed.as_str(), |(_, message)| message);
    note_seen(Some(number), message)
}

/// `Config` tells the caller that nothing was transmitted, which is false once the city took a request.
fn after_sending(error: NfseTransportError) -> NfseTransportError {
    match error {
        NfseTransportError::Config(_) => unclear("O pedido foi enviado, mas a consulta de confirmação falhou."),
        other => other,
    }
}

async fn find_by_rps(
    channel: &RealChannel<'_>,
    permit: &ReleasePermit,
    issuer_cnpj: &str,
    key: &RpsKey,
    cert: &LoadedA1Certificate,
) -> Result<Option<CityNote>, NfseTransportError> {
    let lookup = messages::build_signed_rps_lookup(issuer_cnpj, key, cert)?;
    channel.find_notes(permit, cert, &lookup).await?.settle_by_rps(key)
}

async fn find_by_number(
    channel: &RealChannel<'_>,
    permit: &ReleasePermit,
    issuer_cnpj: &str,
    key: &RpsKey,
    number: u64,
    cert: &LoadedA1Certificate,
) -> Result<CityNote, NfseTransportError> {
    let lookup = messages::build_signed_note_lookup(issuer_cnpj, key.registration(), number, cert)?;
    let reply = channel.find_notes(permit, cert, &lookup).await?;
    reply.settle_by_number(key.registration(), number)
}

/// The registration comes from the stored document id: the settings may have changed since.
fn note_identity(document_id: &str, nfse_number: Option<&str>) -> Result<(RpsKey, u64), NfseTransportError> {
    let key = RpsKey::from_document_id(document_id)?;
    let number = nfse_number
        .and_then(|raw| raw.trim().parse().ok())
        .ok_or_else(|| NfseTransportError::Config("missing São Paulo note number".to_owned()))?;
    Ok((key, number))
}

fn certificate_cnpj(cert: &LoadedA1Certificate) -> Result<&str, NfseTransportError> {
    cert.info()
        .tax_id
        .as_cnpj()
        .ok_or_else(|| NfseTransportError::Config("the certificate has no CNPJ".to_owned()))
}

fn rejected(refusal: CityEvent) -> EmitDpsOutcome {
    EmitDpsOutcome::Rejected {
        code: refusal.code,
        message: refusal.text,
    }
}

/// The test operation never creates a note (manual, pp. 60 and 61). Its reply has the shape of the real one, whose key
/// is optional, so a key is not expected and is never hidden behind "no note was created".
fn validation_summary(alerts: &[CityEvent], numbers: &[String]) -> String {
    let mut summary = match numbers {
        [] => "A prefeitura de São Paulo validou o envio. Nenhuma nota foi criada.".to_owned(),
        _ => format!(
            "A prefeitura de São Paulo validou o envio, mas a resposta do teste cita a nota nº {}.",
            numbers.join(", ")
        ),
    };
    for alert in alerts {
        summary.push_str(&format!(" Alerta {}: {}", alert.code, alert.text));
    }
    summary
}

fn no_real_note_in_test_mode() -> NfseTransportError {
    NfseTransportError::Config("São Paulo test mode never creates notes, so there is nothing to cancel".to_owned())
}

impl NfseProvider for SaoPauloNfseProvider {
    fn code(&self) -> &'static str {
        "sao_paulo"
    }

    fn test_mode_capability(&self) -> TestModeCapability {
        TestModeCapability::ValidateOnly
    }

    fn texts(&self) -> &'static ProviderTexts {
        &texts::TEXTS
    }

    fn not_found_text(&self, environment: NfseEnvironment) -> StateText {
        texts::not_found(environment)
    }

    fn settings_issues(&self, settings: &FirmNfseSettings) -> Vec<SettingsIssue> {
        rules::settings_issues(settings)
    }

    fn emission_issues(&self, check: &EmissionCheck<'_>) -> Vec<String> {
        rules::emission_issues(check)
    }

    fn preview_lines(&self, check: &EmissionCheck<'_>) -> Vec<PreviewLine> {
        rules::preview_lines(check)
    }

    /// The same split as in a national note. The request does not carry it.
    fn fee_split(&self, check: &EmissionCheck<'_>) -> Option<FeeSplit> {
        national_split(check)
    }

    fn split_author(&self) -> SplitAuthor {
        SplitAuthor::Authority
    }

    fn client_questions(&self, check: &EmissionCheck<'_>) -> ClientQuestions {
        ClientQuestions {
            address: check.taker.is_some_and(|taker| taker.document_kind == "cnpj"),
            personal_use: true,
            ..public_body_questions(check)
        }
    }

    fn note_questions(&self, check: &EmissionCheck<'_>) -> NoteQuestions {
        service_day::questions(check)
    }

    fn fixed_iss_lesson(
        &self,
        signed_request: &str,
        settings: &FirmNfseSettings,
        answer: &LotAnswer,
    ) -> Option<FixedIssLesson> {
        fixed_iss::lesson(signed_request, settings, answer)
    }

    /// Codes about a repeated RPS are never reported as a refusal here; they arrive as unclear.
    fn is_duplicate_rejection_code(&self, _code: &str) -> bool {
        false
    }

    fn explain_rejection(&self, code: &str, raw_message: &str) -> PlainRejection {
        refusals::explain(code, raw_message)
    }

    fn verify_authorized_note(
        &self,
        note: &AuthorizedNote,
        expected: &ExpectedNoteIdentity<'_>,
    ) -> Result<(), NoteDoubt> {
        note::verify(&note.xml, expected)
    }

    fn issued_on_date_from_xml(&self, xml: &str) -> Option<String> {
        note::issued_on_date(xml)
    }

    /// `verify` accepts only a note whose total is the fee.
    fn compared_amounts(&self, xml: &str) -> ComparedAmounts {
        ComparedAmounts {
            total: None,
            iss: note::iss_cents(xml),
        }
    }

    fn printable_document(&self, source: &PrintableSource<'_>) -> Result<Document, String> {
        printable::build(source)
    }

    fn deterministic_document_id(&self, payload: &NfseEmissionPayload) -> Result<String, NfseTransportError> {
        let registration = payload.municipal_registration.as_deref().unwrap_or_default();
        RpsKey::new(registration, &payload.document_series, payload.document_number).map(|key| key.document_id())
    }

    fn build_and_sign_emission(
        &self,
        payload: &NfseEmissionPayload,
        document_id: &str,
        cert: &LoadedA1Certificate,
    ) -> Result<String, NfseTransportError> {
        messages::build_signed_lot(payload, &RpsKey::from_document_id(document_id)?, cert)
    }

    fn emit_dps<'a>(
        &'a self,
        request: EmitDpsRequest<'a>,
    ) -> BoxFuture<'a, Result<EmitDpsOutcome, NfseTransportError>> {
        Box::pin(async move {
            match self.endpoint.channel(request.environment) {
                Channel::Test(channel) => self.validate_only(channel, &request).await,
                Channel::Real(channel) => self.issue_real_note(channel, &request).await,
            }
        })
    }

    fn query_by_dps_id<'a>(
        &'a self,
        request: QueryDpsRequest<'a>,
    ) -> BoxFuture<'a, Result<QueryDpsOutcome, NfseTransportError>> {
        Box::pin(async move {
            let Channel::Real(channel) = self.endpoint.channel(request.environment) else {
                return Ok(QueryDpsOutcome::NotFound);
            };
            let permit = self.gate.permit()?;
            let key = RpsKey::from_document_id(request.dps_id)?;
            let note = find_by_rps(&channel, &permit, request.issuer_cnpj, &key, request.cert).await?;
            Ok(note.map_or(QueryDpsOutcome::NotFound, |note| {
                QueryDpsOutcome::Found(note.into_authorized())
            }))
        })
    }

    fn cancel_nfse<'a>(
        &'a self,
        request: CancelNfseRequest<'a>,
    ) -> BoxFuture<'a, Result<CancelNfseOutcome, NfseTransportError>> {
        Box::pin(async move {
            match self.endpoint.channel(request.environment) {
                Channel::Test(_) => Err(no_real_note_in_test_mode()),
                Channel::Real(channel) => self.cancel_real_note(channel, &request).await,
            }
        })
    }

    fn query_cancellation_event<'a>(
        &'a self,
        request: QueryCancellationRequest<'a>,
    ) -> BoxFuture<'a, Result<QueryCancellationOutcome, NfseTransportError>> {
        Box::pin(async move {
            let Channel::Real(channel) = self.endpoint.channel(request.environment) else {
                return Err(no_real_note_in_test_mode());
            };
            let permit = self.gate.permit()?;
            let (key, number) = note_identity(request.dps_id, request.nfse_number)?;
            let note = find_by_number(&channel, &permit, request.issuer_cnpj, &key, number, request.cert).await?;
            match note.status {
                NoteStatus::Cancelled => Ok(QueryCancellationOutcome::Cancelled { event_xml: note.xml }),
                NoteStatus::Normal => Ok(QueryCancellationOutcome::NotFound),
                NoteStatus::Lost => Err(unclear("A nota consta como extraviada na prefeitura.")),
            }
        })
    }
}
