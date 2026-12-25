//! A São Paulo web service played on this machine, with invented replies (#439). No test here reaches the
//! network.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use app::services::certificates::{LoadedA1Certificate, SecretBytes};
use app::services::nfse::provider::{NfseEmissionPayload, NfseEnvironment, NfseProvider};
use app::services::nfse::routing::IBGE_SAO_PAULO;
use app::services::nfse::sao_paulo::SaoPauloNfseProvider;
use app::services::nfse::settings::MunicipalTaxSettings;
use app::services::nfse::tax_rates::rates_on;
use app::services::nfse::xml::{IbsCbsClassification, TakerData};
use app::services::nfse::{ClientAddress, ClientDetails, FeeSplit, NationalFields, SplitRules, split_fee};
use laravel::time::Timestamp;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use crate::common::certs::{GeneratedPfx, generate_ecnpj_pfx};

use super::fixtures::COMPETENCE;
use super::lifecycle_and_http::{TAKER_CNPJ, TEST_CNPJ};
use super::sefin_wire::{build_tls_acceptor, read_http_request};

pub(super) const TEST_SEND: &str = "testeenvio";
pub(super) const SEND: &str = "envioLoteRPS";
pub(super) const LOOKUP: &str = "consultaNFe";
pub(super) const CANCEL: &str = "cancelamentoNFe";
pub(super) const RPS_DATE: &str = "2027-03-05";

/// What the played city does with one request.
#[derive(Clone)]
pub(super) enum Reply {
    /// The city's message inside a SOAP reply.
    Message(String),
    Http(u16),
    Body(String),
    /// Announces a longer body than it sends.
    Cut(String),
    Silence,
}

/// One request the played city received: the last part of its action, and the message inside.
#[derive(Clone, Debug)]
pub(super) struct CityCall {
    pub action: String,
    pub message: String,
}

pub(super) struct MockCity {
    pub url: String,
    ca_der: Vec<u8>,
    calls: Arc<Mutex<Vec<CityCall>>>,
}

impl MockCity {
    /// Answers one reply per request, in order, and stops listening after the last one.
    pub(super) async fn start(pfx: &GeneratedPfx, replies: Vec<Reply>) -> Self {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
        let acceptor = build_tls_acceptor(&pfx.ca_der, &pfx.ca_key_pem);
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let port = listener.local_addr().expect("address").port();
        let calls = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&calls);
        tokio::spawn(async move {
            for reply in replies {
                let (stream, _) = listener.accept().await.expect("accept");
                let mut tls = acceptor.accept(stream).await.expect("client certificate");
                let request = read_http_request(&mut tls).await;
                seen.lock().expect("calls").push(read_call(&request));
                answer(tls, reply).await;
            }
        });
        Self {
            url: format!("https://localhost:{port}/lotenfe.asmx"),
            ca_der: pfx.ca_der.clone(),
            calls,
        }
    }

    /// The provider with its real operations open, which is possible only for this machine.
    pub(super) fn released(&self) -> SaoPauloNfseProvider {
        self.released_with_timeout(Duration::from_secs(10))
    }

    pub(super) fn released_with_timeout(&self, timeout: Duration) -> SaoPauloNfseProvider {
        SaoPauloNfseProvider::released_for_loopback(&self.url, self.ca_der.clone(), timeout).expect("loopback address")
    }

    /// The provider as a firm gets it, only with another address.
    pub(super) fn unreleased(&self) -> SaoPauloNfseProvider {
        SaoPauloNfseProvider::with_endpoint(self.url.clone(), Some(self.ca_der.clone()))
    }

    pub(super) fn calls(&self) -> Vec<CityCall> {
        self.calls.lock().expect("calls").clone()
    }

    pub(super) fn actions(&self) -> Vec<String> {
        self.calls().into_iter().map(|call| call.action).collect()
    }
}

fn read_call(request: &str) -> CityCall {
    let (head, body) = request.split_once("\r\n\r\n").expect("http request");
    let action = head
        .split_once("action=\"http://www.prefeitura.sp.gov.br/nfe/ws/")
        .and_then(|(_, rest)| rest.split('"').next())
        .expect("SOAP action")
        .to_owned();
    let doc = roxmltree::Document::parse(body).expect("SOAP request");
    let field = |name: &str| {
        let mut found = doc.descendants().filter(|node| node.tag_name().name() == name);
        let text = found.next().and_then(|node| node.text()).unwrap_or_default().to_owned();
        assert!(found.next().is_none(), "one {name} expected");
        text
    };
    assert_eq!(field("VersaoSchema"), "2");
    CityCall {
        action,
        message: field("MensagemXML"),
    }
}

async fn answer<S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin>(mut stream: S, reply: Reply) {
    let (status, body, extra) = match reply {
        Reply::Message(message) => (200, soap(&message), 0),
        Reply::Http(status) => (status, "<html/>".to_owned(), 0),
        Reply::Body(body) => (200, body, 0),
        Reply::Cut(message) => (200, soap(&message), 50),
        Reply::Silence => {
            tokio::time::sleep(Duration::from_secs(30)).await;
            return;
        }
    };
    let head = format!(
        "HTTP/1.1 {status} X\r\nContent-Type: application/soap+xml\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len() + extra
    );
    let _ = stream.write_all(format!("{head}{body}").as_bytes()).await;
    let _ = stream.shutdown().await;
    // Closing first can reset the connection before the client has read the whole answer.
    let mut rest = [0u8; 64];
    let client_closes = async { while matches!(stream.read(&mut rest).await, Ok(n) if n > 0) {} };
    let _ = tokio::time::timeout(Duration::from_secs(2), client_closes).await;
}

fn soap(message: &str) -> String {
    let escaped = message.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    format!(
        "<soap:Envelope xmlns:soap=\"http://www.w3.org/2003/05/soap-envelope\"><soap:Body><R xmlns=\"http://www.prefeitura.sp.gov.br/nfe\"><RetornoXML>{escaped}</RetornoXML></R></soap:Body></soap:Envelope>"
    )
}

fn reply_document(root: &str, success: bool, content: &str) -> String {
    format!(
        "<{root} xmlns=\"http://www.prefeitura.sp.gov.br/nfe\"><Cabecalho xmlns=\"\" Versao=\"2\"><Sucesso>{success}</Sucesso></Cabecalho>{content}</{root}>"
    )
}

pub(super) fn event(tag: &str, code: &str, text: &str) -> String {
    format!("<{tag} xmlns=\"\"><Codigo>{code}</Codigo><Descricao>{text}</Descricao></{tag}>")
}

fn errors(root: &str, codes: &[&str]) -> Reply {
    let events: String = codes
        .iter()
        .map(|code| event("Erro", code, "Texto inventado"))
        .collect();
    Reply::Message(reply_document(root, false, &events))
}

fn rps_key(number: i64) -> String {
    format!(
        "<ChaveRPS><InscricaoPrestador>12345678</InscricaoPrestador><SerieRPS>00001</SerieRPS><NumeroRPS>{number}</NumeroRPS></ChaveRPS>"
    )
}

pub(super) fn lot_reply(success: bool, content: &str) -> Reply {
    Reply::Message(reply_document("RetornoEnvioLoteRPS", success, content))
}

/// The city created `note` for the RPS with this number.
pub(super) fn issued_key(rps_number: i64, note: u64) -> String {
    format!(
        "<ChaveNFeRPS xmlns=\"\"><ChaveNFe><InscricaoPrestador>12345678</InscricaoPrestador><NumeroNFe>{note}</NumeroNFe><CodigoVerificacao>ABCD1234</CodigoVerificacao></ChaveNFe>{}</ChaveNFeRPS>",
        rps_key(rps_number)
    )
}

pub(super) fn lot_accepted(rps_number: i64, note: u64) -> Reply {
    lot_reply(true, &issued_key(rps_number, note))
}

pub(super) fn lot_alert(code: &str) -> String {
    event("Alerta", code, "Aviso inventado")
}

pub(super) fn lot_refused(codes: &[&str]) -> Reply {
    errors("RetornoEnvioLoteRPS", codes)
}

pub(super) fn lookup_refused(codes: &[&str]) -> Reply {
    errors("RetornoConsulta", codes)
}

pub(super) fn not_found() -> Reply {
    lookup_refused(&["1106"])
}

pub(super) fn found(notes: &[Note]) -> Reply {
    let notes: String = notes.iter().map(Note::xml).collect();
    Reply::Message(reply_document("RetornoConsulta", true, &notes))
}

/// The city says "not found" and still returns a note.
pub(super) fn not_found_beside(note: &Note) -> Reply {
    let content = event("Erro", "1106", "Texto inventado") + &note.xml();
    Reply::Message(reply_document("RetornoConsulta", false, &content))
}

pub(super) fn cancel_accepted() -> Reply {
    Reply::Message(reply_document("RetornoCancelamentoNFe", true, ""))
}

pub(super) fn cancel_refused(codes: &[&str]) -> Reply {
    errors("RetornoCancelamentoNFe", codes)
}

/// A note as the city returns it, with an invented issuer and client.
#[derive(Clone)]
pub(super) struct Note {
    pub number: u64,
    pub rps_number: i64,
    pub status: &'static str,
    pub issued_at: &'static str,
    pub rps_date: &'static str,
    pub issuer: &'static str,
    /// Empty leaves the number out.
    pub taker: &'static str,
    /// `ValorServicos`, which every note has.
    pub amount: &'static str,
    /// `ValorFinalCobrado`; empty leaves it out.
    pub final_amount: &'static str,
    /// `ValorISS`, which the city calculates.
    pub iss: &'static str,
}

impl Default for Note {
    fn default() -> Self {
        Self {
            number: 321,
            rps_number: 1,
            status: "N",
            issued_at: "2027-03-05T16:12:34",
            rps_date: RPS_DATE,
            issuer: TEST_CNPJ,
            taker: TAKER_CNPJ,
            amount: "1000",
            final_amount: "",
            iss: "50",
        }
    }
}

impl Note {
    pub(super) fn xml(&self) -> String {
        let Self {
            number,
            status,
            issued_at,
            rps_date,
            issuer,
            taker,
            amount,
            final_amount,
            iss,
            ..
        } = self;
        let optional = |tag: &str, value: &str| {
            let element = format!("<{tag}>{value}</{tag}>");
            if value.is_empty() { String::new() } else { element }
        };
        let (taker, charged) = (optional("CNPJ", taker), optional("ValorFinalCobrado", final_amount));
        format!(
            "<NFe xmlns=\"\"><Assinatura>AAAA</Assinatura><ChaveNFe><InscricaoPrestador>12345678</InscricaoPrestador><NumeroNFe>{number}</NumeroNFe><CodigoVerificacao>ABCD1234</CodigoVerificacao></ChaveNFe><DataEmissaoNFe>{issued_at}</DataEmissaoNFe>{}<TipoRPS>RPS</TipoRPS><DataEmissaoRPS>{rps_date}</DataEmissaoRPS><CPFCNPJPrestador><CNPJ>{issuer}</CNPJ></CPFCNPJPrestador><RazaoSocialPrestador>Sociedade Inventada</RazaoSocialPrestador><StatusNFe>{status}</StatusNFe><TributacaoNFe>T</TributacaoNFe><OpcaoSimples>0</OpcaoSimples><ValorServicos>{amount}</ValorServicos><CodigoServico>3220</CodigoServico><ValorCSLL>10</ValorCSLL><AliquotaServicos>0.05</AliquotaServicos><ValorISS>{iss}</ValorISS><ISSRetido>true</ISSRetido><CPFCNPJTomador>{taker}<NIF /></CPFCNPJTomador><RazaoSocialTomador>Empresa Tomadora Ltda</RazaoSocialTomador><Discriminacao>Servicos advocaticios|fatura inventada</Discriminacao>{charged}<RetornoComplementarIBSCBS><ValorIBS>0.62</ValorIBS><ValorCBS>64.42</ValorCBS></RetornoComplementarIBSCBS></NFe>",
            rps_key(self.rps_number)
        )
    }
}

pub(super) fn client_address() -> ClientAddress {
    ClientAddress {
        street: "Rua Inventada".to_owned(),
        number: "100".to_owned(),
        complement: "Sala 5".to_owned(),
        district: "Bela Vista".to_owned(),
        city_ibge: IBGE_SAO_PAULO.to_owned(),
        state: "SP".to_owned(),
        postal_code: "01310000".to_owned(),
    }
}

/// The answers a company client has given: it is no public body.
pub(super) fn city_client() -> ClientDetails {
    ClientDetails {
        address: Some(client_address()),
        personal_use: Some(false),
        public_body_level: Some("0".to_owned()),
        ..ClientDetails::default()
    }
}

fn client() -> TakerData {
    TakerData {
        document_kind: "cnpj".to_owned(),
        document_digits: TAKER_CNPJ.to_owned(),
        name: "Empresa “Tomadora” & Filhos Ltda".to_owned(),
        email: Some("financeiro@cliente.test".to_owned()),
        address: Some(client_address()),
        personal_use: Some(false),
        public_body_level: Some("0".to_owned()),
        federal_state_company: None,
        csll_agreement: None,
    }
}

/// An RPS with every value São Paulo asks for: ISS, IRRF and CSLL withheld by the client, and the 30% reduction.
pub(super) fn emission_payload(environment: NfseEnvironment) -> NfseEmissionPayload {
    NfseEmissionPayload {
        environment,
        issued_at_iso: format!("{RPS_DATE}T14:30:00-03:00"),
        competence_date: COMPETENCE.to_owned(),
        service_date: Some(RPS_DATE.to_owned()),
        document_series: "00001".to_owned(),
        document_number: 1,
        municipality_ibge: IBGE_SAO_PAULO.to_owned(),
        issuer_cnpj: TEST_CNPJ.to_owned(),
        municipal_registration: Some("1.234.567-8".to_owned()),
        op_simp_nac: "1".to_owned(),
        reg_esp_trib: "0".to_owned(),
        taker: Some(client()),
        national_service_code: Some("171401".to_owned()),
        municipal_service_code: Some("03220".to_owned()),
        nbs_code: Some("113011000".to_owned()),
        ibscbs: Some(IbsCbsClassification {
            c_ind_op: "100301".to_owned(),
            cst: "200".to_owned(),
            c_class_trib: "200052".to_owned(),
        }),
        service_description: "Honorários advocatícios\nFatura 2027-0001 – março".to_owned(),
        service_gross_cents: 100_000,
        iss_retained: true,
        iss_rate_bps: Some(500),
        irrf_cents: 1_500,
        csll_cents: 1_000,
        csrf_cents: 0,
        municipal_tax: MunicipalTaxSettings {
            rps_taxation: Some("T".to_owned()),
            fixed_iss_form: None,
        },
        national: NationalFields {
            split: Some(split_of(Some(500), None)),
            ..NationalFields::default()
        },
    }
}

/// R$ 1.000,00 with the reduction, as the payload carries it.
pub(super) fn split_of(iss_rate_bps: Option<i32>, public_level: Option<&str>) -> FeeSplit {
    let rules = SplitRules {
        rates: rates_on(RPS_DATE).expect("rates"),
        iss_rate_bps,
        reduction_bps: 3_000,
        public_level,
    };
    split_fee(100_000, &rules)
}

pub(super) async fn test_certificate() -> (GeneratedPfx, LoadedA1Certificate) {
    let pfx = generate_ecnpj_pfx(TEST_CNPJ, "CityWire#2026");
    let cert = LoadedA1Certificate::open_async(
        SecretBytes::new(pfx.pfx_bytes.clone()),
        SecretBytes::from_string("CityWire#2026".to_owned()),
        Timestamp::from_second(1_797_950_000).expect("valid timestamp"),
    )
    .await
    .expect("open");
    (pfx, cert)
}

/// The document id and the signed lot of `emission_payload`.
pub(super) fn signed_lot(environment: NfseEnvironment, cert: &LoadedA1Certificate) -> (String, String) {
    let provider = SaoPauloNfseProvider::new();
    let payload = emission_payload(environment);
    let id = provider.deterministic_document_id(&payload).expect("document id");
    let xml = provider
        .build_and_sign_emission(&payload, &id, cert)
        .expect("signed lot");
    (id, xml)
}
