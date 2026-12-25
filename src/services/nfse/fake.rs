//! Deterministic offline fake `NfseProvider` for tests (zero network traffic) (#439).

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use laravel::time::Timestamp;
use tokio::sync::Barrier;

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
use super::issuance::brt_datetime_parts;
use super::national_fields::{national_questions, national_split};
use super::national_lines::national_preview_lines;
use super::national_rules::{NATIONAL_NOT_FOUND, NATIONAL_TEXTS, national_emission_issues, national_settings_issues};
use super::note_answers::NoteQuestions;
use super::note_verify::{
    ExpectedNoteIdentity, extract_iso_date_prefix, extract_issued_on_date_from_xml, national_compared_amounts,
    parse_danfse_from_authorized_xml, parse_decimal_cents, tag_text_under, verify_authorized_note_matches_doc,
};
use super::provider::{
    AuthorizedNote, BoxFuture, CancelNfseOutcome, CancelNfseRequest, EmitDpsOutcome, EmitDpsRequest,
    NfseEmissionPayload, NfseEnvironment, NfseProvider, NfseTransportError, QueryCancellationOutcome,
    QueryCancellationRequest, QueryDpsOutcome, QueryDpsRequest, TestModeCapability,
};
use super::settings::FirmNfseSettings;
use super::xml::{DpsPayload, build_dps_id, build_dps_xml, format_cents_decimal};

/// `vServ` of a fee of R$ 1.000,00 at 5% ISS and the full CBS and IBS rates of 2027.
pub const SAMPLE_SERVICE_CENTS: i64 = 90_930;

#[derive(Clone, Debug)]
pub struct RecordedEmit {
    pub dps_id: String,
    pub environment: String,
    pub signed_xml: String,
}

#[derive(Clone, Debug)]
pub struct RecordedCancel {
    pub environment: String,
    pub access_key: Option<String>,
    pub nfse_number: Option<String>,
    pub reason_code: String,
    pub reason_text: String,
}

#[derive(Default)]
struct FakeState {
    emit_queue: VecDeque<Result<EmitDpsOutcome, NfseTransportError>>,
    query_queue: VecDeque<Result<QueryDpsOutcome, NfseTransportError>>,
    cancel_queue: VecDeque<Result<CancelNfseOutcome, NfseTransportError>>,
    cancel_query_queue: VecDeque<Result<QueryCancellationOutcome, NfseTransportError>>,
    emits: Vec<RecordedEmit>,
    queries: Vec<String>,
    query_envs: Vec<String>,
    cancels: Vec<RecordedCancel>,
    cancel_queries: Vec<String>,
    cancel_query_envs: Vec<String>,
    held_emit: Option<Arc<Barrier>>,
    held_query: Option<Arc<Barrier>>,
}

/// One request that left and gets its answer only when the test says so.
pub struct HeldRequest(Arc<Barrier>);

impl HeldRequest {
    fn new() -> Self {
        Self(Arc::new(Barrier::new(2)))
    }

    /// Returns once the request has left.
    pub async fn left(&self) {
        self.0.wait().await;
    }

    /// Lets the authority answer.
    pub async fn answer(&self) {
        self.0.wait().await;
    }
}

/// The authority's side of a `HeldRequest`.
async fn wait_until_answered(held: Option<Arc<Barrier>>) {
    let Some(barrier) = held else { return };
    barrier.wait().await;
    barrier.wait().await;
}

/// Queue-driven fake NFS-e provider used in integration tests; never opens a socket.
#[derive(Clone)]
pub struct FakeNfseProvider {
    provider_code: &'static str,
    test_mode: TestModeCapability,
    state: Arc<Mutex<FakeState>>,
    cancel_query_barrier: Option<Arc<Barrier>>,
}

impl Default for FakeNfseProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl FakeNfseProvider {
    pub fn new() -> Self {
        Self {
            provider_code: "sefin_nacional",
            test_mode: TestModeCapability::Sandbox,
            state: Arc::new(Mutex::new(FakeState::default())),
            cancel_query_barrier: None,
        }
    }

    pub fn validate_only(provider_code: &'static str) -> Self {
        Self {
            provider_code,
            test_mode: TestModeCapability::ValidateOnly,
            state: Arc::new(Mutex::new(FakeState::default())),
            cancel_query_barrier: None,
        }
    }

    /// Every cancellation lookup waits until `parties` of them are waiting, so that callers go on together.
    pub fn with_cancel_lookups_in_step(mut self, parties: usize) -> Self {
        self.cancel_query_barrier = Some(Arc::new(Barrier::new(parties)));
        self
    }

    /// Holds the answer of the next lookup, so that a test can act while the request is on its way.
    pub fn hold_next_query(&self) -> HeldRequest {
        let held = HeldRequest::new();
        self.state.lock().expect("fake lock").held_query = Some(held.0.clone());
        held
    }

    /// The same for the next sending.
    pub fn hold_next_emit(&self) -> HeldRequest {
        let held = HeldRequest::new();
        self.state.lock().expect("fake lock").held_emit = Some(held.0.clone());
        held
    }

    pub fn push_emit(&self, result: Result<EmitDpsOutcome, NfseTransportError>) {
        self.state.lock().expect("fake lock").emit_queue.push_back(result);
    }

    pub fn push_query(&self, result: Result<QueryDpsOutcome, NfseTransportError>) {
        self.state.lock().expect("fake lock").query_queue.push_back(result);
    }

    pub fn push_cancel(&self, result: Result<CancelNfseOutcome, NfseTransportError>) {
        self.state.lock().expect("fake lock").cancel_queue.push_back(result);
    }

    pub fn push_cancel_query(&self, result: Result<QueryCancellationOutcome, NfseTransportError>) {
        self.state
            .lock()
            .expect("fake lock")
            .cancel_query_queue
            .push_back(result);
    }

    pub fn recorded_emits(&self) -> Vec<RecordedEmit> {
        self.state.lock().expect("fake lock").emits.clone()
    }

    pub fn recorded_queries(&self) -> Vec<String> {
        self.state.lock().expect("fake lock").queries.clone()
    }

    pub fn recorded_cancels(&self) -> Vec<RecordedCancel> {
        self.state.lock().expect("fake lock").cancels.clone()
    }

    pub fn recorded_cancel_queries(&self) -> Vec<String> {
        self.state.lock().expect("fake lock").cancel_queries.clone()
    }

    pub fn recorded_query_envs(&self) -> Vec<String> {
        self.state.lock().expect("fake lock").query_envs.clone()
    }

    pub fn recorded_cancel_query_envs(&self) -> Vec<String> {
        self.state.lock().expect("fake lock").cancel_query_envs.clone()
    }

    pub fn sample_authorized(dps_id: &str, nfse_number: &str, issued_at: Timestamp) -> AuthorizedNote {
        Self::sample_authorized_for_env(
            NfseEnvironment::Homologacao,
            dps_id,
            nfse_number,
            "11222333000181",
            "99999999000191",
            SAMPLE_SERVICE_CENTS,
            issued_at,
        )
    }

    /// The note of a request: the same document id, parties and service value.
    fn note_of_request(request: &EmitDpsRequest<'_>, nfse_number: &str) -> AuthorizedNote {
        let sent = |parent: &str, tag: &str| tag_text_under(request.signed_xml, parent, tag);
        let taker = sent("toma", "CNPJ").or_else(|| sent("toma", "CPF"));
        let service = sent("vServPrest", "vServ").and_then(|value| parse_decimal_cents(&value));
        Self::sample_authorized_for_env(
            request.environment,
            request.dps_id,
            nfse_number,
            &sent("prest", "CNPJ").unwrap_or_else(|| "11222333000181".to_owned()),
            &taker.unwrap_or_else(|| "99999999000191".to_owned()),
            service.unwrap_or(SAMPLE_SERVICE_CENTS),
            laravel::now().timestamp(),
        )
    }

    pub fn sample_authorized_full(
        dps_id: &str,
        nfse_number: &str,
        issuer_cnpj: &str,
        taker_doc: &str,
        service_cents: i64,
        issued_at: Timestamp,
    ) -> AuthorizedNote {
        Self::sample_authorized_for_env(
            NfseEnvironment::Homologacao,
            dps_id,
            nfse_number,
            issuer_cnpj,
            taker_doc,
            service_cents,
            issued_at,
        )
    }

    pub fn sample_authorized_for_env(
        environment: NfseEnvironment,
        dps_id: &str,
        nfse_number: &str,
        issuer_cnpj: &str,
        taker_doc: &str,
        service_cents: i64,
        issued_at: Timestamp,
    ) -> AuthorizedNote {
        let (y, m, d, hh, mm, ss) = brt_datetime_parts(issued_at);
        let dh_proc = format!("{y:04}-{m:02}-{d:02}T{hh:02}:{mm:02}:{ss:02}-03:00");
        Self::sample_authorized_with_dh_proc(
            environment,
            dps_id,
            nfse_number,
            issuer_cnpj,
            taker_doc,
            service_cents,
            Some(&dh_proc),
        )
    }

    pub fn sample_authorized_with_dh_proc(
        environment: NfseEnvironment,
        dps_id: &str,
        nfse_number: &str,
        issuer_cnpj: &str,
        taker_doc: &str,
        service_cents: i64,
        dh_proc: Option<&str>,
    ) -> AuthorizedNote {
        let num_pad = format!(
            "{:0>13}",
            nfse_number.chars().filter(char::is_ascii_digit).collect::<String>()
        );
        let access_key = format!("410690222{issuer_cnpj}{num_pad}2701000010A7K0");
        let v_serv = format_cents_decimal(service_cents);
        let taker_tag = if taker_doc.len() == 11 { "CPF" } else { "CNPJ" };
        let tp_amb = environment.tp_amb();
        let dh_tag = dh_proc.map(|v| format!("<dhProc>{v}</dhProc>")).unwrap_or_default();
        let xml = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
<NFSe xmlns=\"http://www.sped.fazenda.gov.br/nfse\" versao=\"1.02\">\
<infNFSe Id=\"NFS{access_key}\"><nNFSe>{nfse_number}</nNFSe>{dh_tag}\
<emit><CNPJ>{issuer_cnpj}</CNPJ><xNome>Escritorio Modelo</xNome></emit>\
<valores><vLiq>{v_serv}</vLiq></valores>\
<DPS versao=\"1.02\"><infDPS Id=\"{dps_id}\"><tpAmb>{tp_amb}</tpAmb><dCompet>2027-01-01</dCompet>\
<cLocEmi>4106902</cLocEmi><prest><CNPJ>{issuer_cnpj}</CNPJ><regTrib><opSimpNac>1</opSimpNac><regEspTrib>0</regEspTrib></regTrib></prest>\
<toma><{taker_tag}>{taker_doc}</{taker_tag}><xNome>Cliente Modelo Ltda</xNome></toma>\
<serv><cServ><cTribNac>171401</cTribNac><xDescServ>Servicos advocaticios</xDescServ></cServ></serv>\
<valores><vServPrest><vServ>{v_serv}</vServ></vServPrest></valores></infDPS></DPS></infNFSe></NFSe>"
        );
        AuthorizedNote {
            access_key: Some(access_key),
            nfse_number: Some(nfse_number.to_owned()),
            issued_at: dh_proc.and_then(|v| v.parse::<Timestamp>().ok()),
            issued_on_date: dh_proc.and_then(extract_iso_date_prefix),
            xml,
        }
    }
}

impl NfseProvider for FakeNfseProvider {
    fn code(&self) -> &'static str {
        self.provider_code
    }

    fn test_mode_capability(&self) -> TestModeCapability {
        self.test_mode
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
        let mut state = self.state.lock().expect("fake lock");
        state.emits.push(RecordedEmit {
            dps_id: request.dps_id.to_owned(),
            environment: request.environment.as_db().to_owned(),
            signed_xml: request.signed_xml.to_owned(),
        });
        let default_num = format!("{}", 1000 + state.emits.len());
        let resp = state.emit_queue.pop_front().unwrap_or_else(|| {
            Ok(EmitDpsOutcome::Authorized(Self::note_of_request(
                &request,
                &default_num,
            )))
        });
        let held = state.held_emit.take();
        Box::pin(async move {
            wait_until_answered(held).await;
            resp
        })
    }

    fn query_by_dps_id<'a>(
        &'a self,
        request: QueryDpsRequest<'a>,
    ) -> BoxFuture<'a, Result<QueryDpsOutcome, NfseTransportError>> {
        let mut state = self.state.lock().expect("fake lock");
        state.queries.push(request.dps_id.to_owned());
        state.query_envs.push(request.environment.as_db().to_owned());
        let resp = state.query_queue.pop_front().unwrap_or(Ok(QueryDpsOutcome::NotFound));
        let held = state.held_query.take();
        Box::pin(async move {
            wait_until_answered(held).await;
            resp
        })
    }

    fn cancel_nfse<'a>(
        &'a self,
        request: CancelNfseRequest<'a>,
    ) -> BoxFuture<'a, Result<CancelNfseOutcome, NfseTransportError>> {
        let mut state = self.state.lock().expect("fake lock");
        state.cancels.push(RecordedCancel {
            environment: request.environment.as_db().to_owned(),
            access_key: request.access_key.map(str::to_owned),
            nfse_number: request.nfse_number.map(str::to_owned),
            reason_code: request.reason_code.to_owned(),
            reason_text: request.reason_text.to_owned(),
        });
        let resp = state.cancel_queue.pop_front().unwrap_or_else(|| {
            Ok(CancelNfseOutcome::Cancelled {
                event_xml: format!(
                    "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
<evento xmlns=\"http://www.sped.fazenda.gov.br/nfse\" versao=\"1.02\"><infEvento Id=\"EVT{}\"><e101101/></infEvento></evento>",
                    request.access_key.or(request.nfse_number).unwrap_or("0")
                ),
            })
        });
        Box::pin(async move { resp })
    }

    fn query_cancellation_event<'a>(
        &'a self,
        request: QueryCancellationRequest<'a>,
    ) -> BoxFuture<'a, Result<QueryCancellationOutcome, NfseTransportError>> {
        let mut state = self.state.lock().expect("fake lock");
        state.cancel_queries.push(
            request
                .access_key
                .or(request.nfse_number)
                .unwrap_or_default()
                .to_owned(),
        );
        state.cancel_query_envs.push(request.environment.as_db().to_owned());
        let resp = state
            .cancel_query_queue
            .pop_front()
            .unwrap_or(Ok(QueryCancellationOutcome::NotFound));
        let barrier = self.cancel_query_barrier.clone();
        Box::pin(async move {
            if let Some(barrier) = barrier {
                barrier.wait().await;
            }
            resp
        })
    }
}
