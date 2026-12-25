//! Sistema Nacional NFS-e (Sefin Nacional, layout 1.02) REST + mTLS provider implementation (#439, #459, ADR 0086).

use std::time::Duration;

use laravel::http::client::reqwest;
use serde_json::json;

use crate::services::certificates::{LoadedA1Certificate, XmlSignatureAlgorithm, sign_xml_enveloped};
use crate::services::pdf::Document;

use super::contract::{
    ClientQuestions, ComparedAmounts, EmissionCheck, NoteDoubt, PreviewLine, PrintableSource, ProviderTexts,
    SettingsIssue, SplitAuthor, StateText,
};
use super::danfse::build_danfse_pdf_document;
use super::errors::{PlainRejection, explain_rejection, is_duplicate_rejection_code};
use super::fee_split::FeeSplit;
use super::fixed_iss::{FixedIssLesson, LotAnswer};
use super::national_fields::{national_questions, national_split};
use super::national_lines::national_preview_lines;
use super::national_rules::{NATIONAL_NOT_FOUND, NATIONAL_TEXTS, national_emission_issues, national_settings_issues};
use super::note_answers::NoteQuestions;
use super::note_verify::{
    ExpectedNoteIdentity, extract_issued_on_date_from_xml, national_compared_amounts, parse_danfse_from_authorized_xml,
    verify_authorized_note_matches_doc,
};
use super::provider::{
    AuthorizedNote, BoxFuture, CancelNfseOutcome, CancelNfseRequest, EmitDpsOutcome, EmitDpsRequest,
    NfseEmissionPayload, NfseEnvironment, NfseProvider, NfseTransportError, QueryCancellationOutcome,
    QueryCancellationRequest, QueryDpsOutcome, QueryDpsRequest, TestModeCapability,
};
use super::sefin_reply::{
    DpsLookupResponse, note_without_document, parse_cancel_response, parse_emit_response, parse_event_query_response,
    parse_lookup_nfse_response, read_bounded_json,
};
use super::settings::FirmNfseSettings;
pub use super::wire::MAX_REPLY_BYTES as MAX_SEFIN_JSON_BYTES;
use super::wire::{build_mtls_client, map_reqwest_err};
use super::xml::{
    CancelEventPayload, DpsPayload, build_cancel_event_id, build_cancel_event_xml, build_dps_id, build_dps_xml,
    gzip_base64_encode,
};

/// Restricted production has one address, and its published schema is 1.02.
pub const SEFIN_HOMOLOGACAO_BASE_URL: &str = "https://sefin.producaorestrita.nfse.gov.br/API/SefinNacional";
/// Production receives layout 1.02 at `/v2`; `/SefinNacional` is the old layout 1.01. The contributor manual only
/// describes the paths under the old address, so their use under `/v2` is still unproven (ADR 0086).
pub const SEFIN_PRODUCAO_BASE_URL: &str = "https://sefin.nfse.gov.br/v2";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

/// Sefin Nacional API client (REST/JSON over rustls mTLS).
#[derive(Clone, Debug)]
pub struct SefinNacionalProvider {
    homologacao_base_url: String,
    producao_base_url: String,
    extra_root_ca_der: Option<Vec<u8>>,
}

impl Default for SefinNacionalProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl SefinNacionalProvider {
    pub fn new() -> Self {
        Self {
            homologacao_base_url: SEFIN_HOMOLOGACAO_BASE_URL.to_owned(),
            producao_base_url: SEFIN_PRODUCAO_BASE_URL.to_owned(),
            extra_root_ca_der: None,
        }
    }

    /// Creates a provider pointing to a custom base URL (used strictly for loopback mock server tests).
    pub fn with_base_urls(homologacao: String, producao: String, extra_root_ca_der: Option<Vec<u8>>) -> Self {
        Self {
            homologacao_base_url: homologacao.trim_end_matches('/').to_owned(),
            producao_base_url: producao.trim_end_matches('/').to_owned(),
            extra_root_ca_der,
        }
    }

    fn base_url(&self, env: NfseEnvironment) -> &str {
        match env {
            NfseEnvironment::Homologacao => &self.homologacao_base_url,
            NfseEnvironment::Producao => &self.producao_base_url,
        }
    }

    fn build_client(&self, cert: &LoadedA1Certificate) -> Result<reqwest::Client, NfseTransportError> {
        build_mtls_client(cert, REQUEST_TIMEOUT, self.extra_root_ca_der.as_deref())
    }
}

/// Last barrier before a real note is created or cancelled: the handlers refuse earlier, with a message
/// for the user.
fn refuse_unreleased_production(environment: NfseEnvironment) -> Result<(), NfseTransportError> {
    if environment == NfseEnvironment::Producao && !super::NFSE_PRODUCTION_RELEASED {
        return Err(NfseTransportError::Config(
            "production operations are not released".to_owned(),
        ));
    }
    Ok(())
}

impl NfseProvider for SefinNacionalProvider {
    fn code(&self) -> &'static str {
        "sefin_nacional"
    }

    fn test_mode_capability(&self) -> TestModeCapability {
        TestModeCapability::Sandbox
    }

    fn texts(&self) -> &'static ProviderTexts {
        &NATIONAL_TEXTS
    }

    fn not_found_text(&self, _environment: NfseEnvironment) -> StateText {
        NATIONAL_NOT_FOUND
    }

    fn settings_issues(&self, settings: &FirmNfseSettings) -> Vec<SettingsIssue> {
        national_settings_issues(settings)
    }

    fn emission_issues(&self, check: &EmissionCheck<'_>) -> Vec<String> {
        national_emission_issues(check)
    }

    fn preview_lines(&self, check: &EmissionCheck<'_>) -> Vec<PreviewLine> {
        national_preview_lines(check)
    }

    fn fee_split(&self, check: &EmissionCheck<'_>) -> Option<FeeSplit> {
        national_split(check)
    }

    fn split_author(&self) -> SplitAuthor {
        SplitAuthor::ActaZ
    }

    fn client_questions(&self, check: &EmissionCheck<'_>) -> ClientQuestions {
        national_questions(check)
    }

    fn note_questions(&self, _check: &EmissionCheck<'_>) -> NoteQuestions {
        NoteQuestions::default()
    }

    /// The national layout has a value of its own for a fixed ISS and sends no rate with it.
    fn fixed_iss_lesson(&self, _: &str, _: &FirmNfseSettings, _: &LotAnswer) -> Option<FixedIssLesson> {
        None
    }

    fn is_duplicate_rejection_code(&self, code: &str) -> bool {
        is_duplicate_rejection_code(code)
    }

    fn explain_rejection(&self, code: &str, raw_message: &str) -> PlainRejection {
        explain_rejection(code, raw_message)
    }

    fn verify_authorized_note(
        &self,
        note: &AuthorizedNote,
        expected: &ExpectedNoteIdentity<'_>,
    ) -> Result<(), NoteDoubt> {
        verify_authorized_note_matches_doc(note, expected).map_err(NoteDoubt::NotOurs)
    }

    fn issued_on_date_from_xml(&self, xml: &str) -> Option<String> {
        extract_issued_on_date_from_xml(xml)
    }

    fn compared_amounts(&self, xml: &str) -> ComparedAmounts {
        national_compared_amounts(xml)
    }

    fn printable_document(&self, source: &PrintableSource<'_>) -> Result<Document, String> {
        parse_danfse_from_authorized_xml(source).map(|view| build_danfse_pdf_document(&view))
    }

    fn deterministic_document_id(&self, payload: &NfseEmissionPayload) -> Result<String, NfseTransportError> {
        build_dps_id(
            &payload.municipality_ibge,
            &payload.issuer_cnpj,
            &payload.document_series,
            payload.document_number,
        )
    }

    fn build_and_sign_emission(
        &self,
        payload: &NfseEmissionPayload,
        document_id: &str,
        cert: &LoadedA1Certificate,
    ) -> Result<String, NfseTransportError> {
        let dps = DpsPayload::from_emission(payload, document_id)?;
        let unsigned = build_dps_xml(&dps)?;
        sign_xml_enveloped(cert, &unsigned, document_id, XmlSignatureAlgorithm::RsaSha256)
            .map_err(|_| NfseTransportError::Config("failed to sign DPS XML".to_owned()))
    }

    fn emit_dps<'a>(
        &'a self,
        request: EmitDpsRequest<'a>,
    ) -> BoxFuture<'a, Result<EmitDpsOutcome, NfseTransportError>> {
        Box::pin(async move {
            refuse_unreleased_production(request.environment)?;
            let client = self.build_client(request.cert)?;
            let encoded = gzip_base64_encode(request.signed_xml)
                .map_err(|_| NfseTransportError::Config("failed to compress DPS XML".to_owned()))?;
            let url = format!("{}/nfse", self.base_url(request.environment));
            let resp = client
                .post(&url)
                .json(&json!({ "dpsXmlGZipB64": encoded }))
                .send()
                .await
                .map_err(map_reqwest_err)?;
            parse_emit_response(resp).await
        })
    }

    fn query_by_dps_id<'a>(
        &'a self,
        request: QueryDpsRequest<'a>,
    ) -> BoxFuture<'a, Result<QueryDpsOutcome, NfseTransportError>> {
        Box::pin(async move {
            let client = self.build_client(request.cert)?;
            let base = self.base_url(request.environment);
            let dps_url = format!("{base}/dps/{}", request.dps_id);
            let resp = client.get(&dps_url).send().await.map_err(map_reqwest_err)?;
            if resp.status().as_u16() == 404 {
                return Ok(QueryDpsOutcome::NotFound);
            }
            if !resp.status().is_success() {
                return Err(NfseTransportError::Ambiguous(format!(
                    "HTTP {}",
                    resp.status().as_u16()
                )));
            }
            let lookup: DpsLookupResponse = read_bounded_json(resp, "invalid DPS lookup JSON").await?;
            let nfse_url = format!("{base}/nfse/{}", lookup.chave_acesso);
            let nfse_resp = client.get(&nfse_url).send().await;
            let nfse_resp = nfse_resp.map_err(|_| note_without_document(&lookup.chave_acesso))?;
            parse_lookup_nfse_response(nfse_resp, &lookup.chave_acesso).await
        })
    }

    fn cancel_nfse<'a>(
        &'a self,
        request: CancelNfseRequest<'a>,
    ) -> BoxFuture<'a, Result<CancelNfseOutcome, NfseTransportError>> {
        Box::pin(async move {
            refuse_unreleased_production(request.environment)?;
            let access_key = request
                .access_key
                .filter(|v| !v.is_empty())
                .ok_or_else(|| NfseTransportError::Config("missing access_key for Sefin cancellation".to_owned()))?;
            let event_xml = build_cancel_event_xml(&CancelEventPayload {
                environment: request.environment,
                event_at_iso: request.event_at_iso.to_owned(),
                issuer_cnpj: request.issuer_cnpj.to_owned(),
                access_key: access_key.to_owned(),
                reason_code: request.reason_code.to_owned(),
                reason_text: request.reason_text.to_owned(),
            })?;
            let event_id = build_cancel_event_id(access_key);
            let signed_event =
                sign_xml_enveloped(request.cert, &event_xml, &event_id, XmlSignatureAlgorithm::RsaSha256)
                    .map_err(|_| NfseTransportError::Config("failed to sign cancellation event XML".to_owned()))?;
            let client = self.build_client(request.cert)?;
            let encoded = gzip_base64_encode(&signed_event)
                .map_err(|_| NfseTransportError::Config("failed to compress event XML".to_owned()))?;
            let url = format!("{}/nfse/{access_key}/eventos", self.base_url(request.environment));
            let resp = client
                .post(&url)
                .json(&json!({ "pedidoRegistroEventoXmlGZipB64": encoded }))
                .send()
                .await
                .map_err(map_reqwest_err)?;
            parse_cancel_response(resp, access_key).await
        })
    }

    fn query_cancellation_event<'a>(
        &'a self,
        request: QueryCancellationRequest<'a>,
    ) -> BoxFuture<'a, Result<QueryCancellationOutcome, NfseTransportError>> {
        Box::pin(async move {
            let access_key = request
                .access_key
                .filter(|v| !v.is_empty())
                .ok_or_else(|| NfseTransportError::Config("missing access_key for event query".to_owned()))?;
            let client = self.build_client(request.cert)?;
            let url = format!("{}/nfse/{access_key}/eventos", self.base_url(request.environment));
            let resp = client.get(&url).send().await.map_err(map_reqwest_err)?;
            parse_event_query_response(resp, access_key).await
        })
    }
}
