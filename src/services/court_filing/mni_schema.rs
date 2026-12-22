//! Official CNJ MNI 2.2.2 SOAP 1.1 request builder and response parser (#436, ADR 0079).
//!
//! Schema sources (accessed 2026-12-22):
//! - Official CNJ MNI 2.2.2 specification PDF:
//!   `https://www.cnj.jus.br/wp-content/uploads/2015/05/interoperabilidade_2.2.2.pdf`
//! - CNJ MNI 2.2.2 WSDL & XSDs (`servico-intercomunicacao-2.2.2.wsdl`,
//!   `tipos-servico-intercomunicacao-2.2.2.xsd`, `intercomunicacao-2.2.2.xsd`), defining:
//!   - Service namespace: `http://www.cnj.jus.br/servico-intercomunicacao-2.2.2/`
//!   - Service types namespace (`elementFormDefault="qualified"`):
//!     `http://www.cnj.jus.br/tipos-servico-intercomunicacao-2.2.2`
//!   - Core objects namespace (`elementFormDefault="qualified"`):
//!     `http://www.cnj.jus.br/intercomunicacao-2.2.2`
//!   - SOAPAction: `http://www.cnj.jus.br/servico-intercomunicacao-2.2.2/entregarManifestacaoProcessual`
//!   - `tipoEntregarManifestacaoProcessual` sequence:
//!     `idManifestante?`, `senhaManifestante?`, (`numeroProcesso` | `dadosBasicos`),
//!     `documento*`, `dataEnvio`, `parametros*`
//!   - `tipoDocumento`: attributes `idDocumento?`, `tipoDocumento` (required TPU code),
//!     `mimetype?`, `nivelSigilo?` (0=público, 1=segredo de justiça), `hash?`, `descricao?`,
//!     `tipoDocumentoLocal?`; child sequence: `conteudo?` (`base64Binary`), `assinatura*` (`tipoAssinatura`)
//!   - `tipoEntregarManifestacaoProcessualResposta` sequence:
//!     `sucesso`, `mensagem`, `protocoloRecebimento`, `dataOperacao` (`AAAAMMDDHHMMSS`), `recibo?` (`base64Binary`)

use base64::Engine;
use laravel::time::Timestamp;
use xmlparser::{ElementEnd, Token, Tokenizer};

use crate::models::filing_proof::{MAX_PROOF_KILOBYTES, PROOF_MIME_TYPES};
use crate::services::court_filing::credentials::SecretBytes;
use crate::services::court_filing::mni_cert::DetachedDocumentSignature;
use crate::services::court_filing::pje_mni::{MniResponse, MniTransportError};
use crate::services::vault;

pub const MNI_SOAP_ACTION: &str = "http://www.cnj.jus.br/servico-intercomunicacao-2.2.2/entregarManifestacaoProcessual";
pub const NS_SOAP: &str = "http://schemas.xmlsoap.org/soap/envelope/";
pub const NS_SERVICE: &str = "http://www.cnj.jus.br/servico-intercomunicacao-2.2.2/";
pub const NS_TYPES: &str = "http://www.cnj.jus.br/tipos-servico-intercomunicacao-2.2.2";
pub const NS_INTER: &str = "http://www.cnj.jus.br/intercomunicacao-2.2.2";

const MAX_RECEIPT_BYTES: usize = MAX_PROOF_KILOBYTES as usize * 1024;
const SAO_PAULO_TZ: &str = "America/Sao_Paulo";

pub struct MniDocumentPayload {
    pub id_documento: String,
    pub tipo_documento: &'static str,
    pub mimetype: String,
    pub nivel_sigilo: u8,
    pub hash_sha256: String,
    pub descricao: String,
    pub bytes: SecretBytes,
    pub signature: Option<DetachedDocumentSignature>,
}

pub struct MniManifestacaoRequest<'a> {
    pub id_manifestante: Option<&'a str>,
    pub senha_manifestante: Option<&'a SecretBytes>,
    pub numero_processo: &'a str,
    pub data_envio: &'a str,
    pub documents: &'a [MniDocumentPayload],
}

/// Maps ActaZ attachment roles to CNJ TPU document type codes (Res. CNJ 46).
///
/// TODO(homologation): verify the exact national TPU `tipoDocumento` and tribunal-local
/// `tipoDocumentoLocal` codes accepted by each target PJe tribunal before enabling it.
pub fn tpu_document_code(role: &str) -> &'static str {
    match role {
        "petition" => "13",   // Petição (TPU)
        "procuracao" => "31", // Procuração (TPU)
        "guia" => "70",       // Guia de recolhimento / custas (TPU)
        "evidence" => "63",   // Documento de comprovação / prova (TPU)
        _ => "63",
    }
}

/// Formats `Timestamp` as MNI 2.2.2 `tipoDataHora` (`AAAAMMDDHHMMSS` in `America/Sao_Paulo`).
pub fn format_mni_datetime(ts: Timestamp) -> String {
    let zoned = ts.in_tz(SAO_PAULO_TZ).expect("America/Sao_Paulo tzdb");
    format!(
        "{:04}{:02}{:02}{:02}{:02}{:02}",
        zoned.year(),
        zoned.month(),
        zoned.day(),
        zoned.hour(),
        zoned.minute(),
        zoned.second()
    )
}

/// Parses MNI 2.2.2 `tipoDataHora` (`AAAAMMDDHHMMSS` in `America/Sao_Paulo`) into `Timestamp`.
pub fn parse_mni_datetime(raw: &str) -> Option<Timestamp> {
    let digits = raw.trim();
    if digits.len() != 14 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let year: i16 = digits[0..4].parse().ok()?;
    let month: i8 = digits[4..6].parse().ok()?;
    let day: i8 = digits[6..8].parse().ok()?;
    let hour: i8 = digits[8..10].parse().ok()?;
    let minute: i8 = digits[10..12].parse().ok()?;
    let second: i8 = digits[12..14].parse().ok()?;
    let dt = laravel::time::civil::DateTime::new(year, month, day, hour, minute, second, 0).ok()?;
    dt.in_tz(SAO_PAULO_TZ).ok().map(|z| z.timestamp())
}

/// Builds a CNJ MNI 2.2.2 `entregarManifestacaoProcessual` SOAP 1.1 envelope in strict XSD order.
/// Returns `SecretBytes` so sealed-case content and credentials are zeroized on drop.
pub fn build_entregar_manifestacao_soap(req: &MniManifestacaoRequest<'_>) -> SecretBytes {
    let mut xml = String::with_capacity(1024);
    xml.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>");
    xml.push_str(&format!(
        "<soapenv:Envelope xmlns:soapenv=\"{NS_SOAP}\" xmlns:ser=\"{NS_SERVICE}\" \
         xmlns:tip=\"{NS_TYPES}\" xmlns:inter=\"{NS_INTER}\">"
    ));
    xml.push_str("<soapenv:Header/><soapenv:Body><ser:entregarManifestacaoProcessual>");
    append_optional_auth(&mut xml, req.id_manifestante, req.senha_manifestante);
    xml.push_str("<tip:numeroProcesso>");
    xml.push_str(&xml_escape(req.numero_processo));
    xml.push_str("</tip:numeroProcesso>");
    for doc in req.documents {
        append_document_xml(&mut xml, doc);
    }
    xml.push_str("<tip:dataEnvio>");
    xml.push_str(&xml_escape(req.data_envio));
    xml.push_str("</tip:dataEnvio>");
    xml.push_str("</ser:entregarManifestacaoProcessual></soapenv:Body></soapenv:Envelope>");
    SecretBytes::from_string(xml)
}

fn append_optional_auth(xml: &mut String, id: Option<&str>, senha: Option<&SecretBytes>) {
    if let Some(id_val) = id.map(str::trim).filter(|v| !v.is_empty()) {
        xml.push_str("<tip:idManifestante>");
        xml.push_str(&xml_escape(id_val));
        xml.push_str("</tip:idManifestante>");
    }
    if let Some(pw) = senha.and_then(|s| s.as_str().ok()).filter(|v| !v.is_empty()) {
        xml.push_str("<tip:senhaManifestante>");
        xml.push_str(&xml_escape(pw));
        xml.push_str("</tip:senhaManifestante>");
    }
}

fn append_document_xml(xml: &mut String, doc: &MniDocumentPayload) {
    xml.push_str(&format!(
        "<tip:documento idDocumento=\"{}\" tipoDocumento=\"{}\" mimetype=\"{}\" \
         nivelSigilo=\"{}\" hash=\"{}\" descricao=\"{}\">",
        xml_escape(&doc.id_documento),
        xml_escape(doc.tipo_documento),
        xml_escape(&doc.mimetype),
        doc.nivel_sigilo,
        xml_escape(&doc.hash_sha256),
        xml_escape(&doc.descricao),
    ));
    xml.push_str("<inter:conteudo>");
    let encoded = base64::engine::general_purpose::STANDARD.encode(doc.bytes.as_slice());
    xml.push_str(&encoded);
    xml.push_str("</inter:conteudo>");
    if let Some(sig) = &doc.signature {
        append_signature_xml(xml, sig);
    }
    xml.push_str("</tip:documento>");
}

fn append_signature_xml(xml: &mut String, sig: &DetachedDocumentSignature) {
    xml.push_str(&format!(
        "<inter:assinatura assinatura=\"{}\" dataAssinatura=\"{}\" cadeiaCertificado=\"{}\" \
         algoritmoHash=\"{}\" codificacaoCertificado=\"PEM\"/>",
        xml_escape(&sig.signature_b64),
        xml_escape(&sig.signed_at_mni),
        xml_escape(&sig.cert_chain_pem),
        xml_escape(&sig.algorithm),
    ));
}

#[derive(Default)]
struct ParsedReply {
    has_fault: bool,
    has_response: bool,
    sucesso: Option<String>,
    mensagem: Option<String>,
    protocolo: Option<String>,
    data_operacao: Option<String>,
    recibo_b64: Option<String>,
}

/// Parses an MNI 2.2.2 `entregarManifestacaoProcessualResposta` SOAP XML body.
///
/// Any SOAP Fault, CAPTCHA/HTML page, malformed XML, `sucesso=false`, missing `protocoloRecebimento`,
/// or invalid/missing PDF `recibo` returns a `MniTransportError` that maps to `handoff_required`.
pub fn parse_entregar_manifestacao_reply(body: &[u8]) -> Result<MniResponse, MniTransportError> {
    let text = std::str::from_utf8(body).map_err(|_| MniTransportError::UnreadableReply)?;
    if looks_like_captcha_or_html(text) {
        return Err(MniTransportError::CaptchaOrBlock);
    }
    let parsed = extract_reply_fields(text)?;
    validate_parsed_reply(parsed)
}

fn looks_like_captcha_or_html(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    lower.contains("g-recaptcha")
        || lower.contains("h-captcha")
        || lower.contains("cf-turnstile")
        || lower.contains("<!doctype html")
        || lower.contains("<html")
}

fn extract_reply_fields(xml: &str) -> Result<ParsedReply, MniTransportError> {
    let mut parsed = ParsedReply::default();
    let mut stack: Vec<String> = Vec::new();
    for token in Tokenizer::from(xml) {
        let token = token.map_err(|_| MniTransportError::UnreadableReply)?;
        handle_xml_token(token, &mut stack, &mut parsed);
    }
    Ok(parsed)
}

fn handle_xml_token(token: Token<'_>, stack: &mut Vec<String>, parsed: &mut ParsedReply) {
    match token {
        Token::ElementStart { local, .. } => {
            let name = local.as_str();
            if name == "Fault" {
                parsed.has_fault = true;
            } else if name == "entregarManifestacaoProcessualResposta" {
                parsed.has_response = true;
            }
            stack.push(name.to_string());
        }
        Token::ElementEnd {
            end: ElementEnd::Close(_, _) | ElementEnd::Empty,
            ..
        } => {
            stack.pop();
        }
        Token::Text { text } => append_field_text(stack, parsed, &xml_unescape(text.as_str())),
        Token::Cdata { text, .. } => append_field_text(stack, parsed, text.as_str()),
        _ => {}
    }
}

fn append_field_text(stack: &[String], parsed: &mut ParsedReply, value: &str) {
    let in_reply = stack.iter().any(|el| el == "entregarManifestacaoProcessualResposta");
    if !in_reply {
        return;
    }
    let Some(current) = stack.last().map(String::as_str) else {
        return;
    };
    let slot = match current {
        "sucesso" => &mut parsed.sucesso,
        "mensagem" => &mut parsed.mensagem,
        "protocoloRecebimento" => &mut parsed.protocolo,
        "dataOperacao" => &mut parsed.data_operacao,
        "recibo" => &mut parsed.recibo_b64,
        _ => return,
    };
    slot.get_or_insert_with(String::new).push_str(value);
}

fn validate_parsed_reply(parsed: ParsedReply) -> Result<MniResponse, MniTransportError> {
    if parsed.has_fault {
        return Err(MniTransportError::Fault("mni_soap_fault"));
    }
    if !parsed.has_response {
        return Err(MniTransportError::UnreadableReply);
    }
    let ok = matches!(parsed.sucesso.as_deref().map(str::trim), Some("true" | "1" | "TRUE"));
    if !ok {
        return Err(MniTransportError::Fault("mni_rejected_by_court"));
    }
    let protocol = parsed
        .protocolo
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.chars().count() <= 120)
        .ok_or(MniTransportError::MissingProtocolNumber)?;
    let filed_at = parsed
        .data_operacao
        .as_deref()
        .and_then(parse_mni_datetime)
        .ok_or(MniTransportError::UnreadableReply)?;
    let receipt_pdf = decode_and_verify_receipt(parsed.recibo_b64.as_deref())?;
    Ok(MniResponse {
        protocol_number: protocol.to_string(),
        filed_at,
        receipt_pdf,
        external_reference: Some(protocol.to_string()),
        evidence_screenshots: Vec::new(),
    })
}

fn decode_and_verify_receipt(raw_b64: Option<&str>) -> Result<Vec<u8>, MniTransportError> {
    let encoded = raw_b64.ok_or(MniTransportError::UnreadableReply)?;
    let compact: String = encoded.chars().filter(|c| !c.is_whitespace()).collect();
    if compact.is_empty() {
        return Err(MniTransportError::UnreadableReply);
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(compact)
        .map_err(|_| MniTransportError::UnreadableReply)?;
    if bytes.is_empty() || bytes.len() > MAX_RECEIPT_BYTES {
        return Err(MniTransportError::UnreadableReply);
    }
    let mime = vault::sniff_mime(&bytes).filter(|m| PROOF_MIME_TYPES.contains(m));
    if mime.is_none() {
        return Err(MniTransportError::UnreadableReply);
    }
    Ok(bytes)
}

pub fn xml_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

fn xml_unescape(input: &str) -> String {
    input
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn datetime_roundtrips_in_sao_paulo_format() {
        let ts = parse_mni_datetime("20261222143948").expect("parse");
        assert_eq!(format_mni_datetime(ts), "20261222143948");
        assert!(parse_mni_datetime("2026-12-22").is_none());
        assert!(parse_mni_datetime("20261399999999").is_none());
    }

    #[test]
    fn builds_official_mni_222_envelope_and_escapes_accented_text() {
        let pdf = b"%PDF-1.4\n%%EOF\n";
        let doc = MniDocumentPayload {
            id_documento: "1".to_string(),
            tipo_documento: tpu_document_code("petition"),
            mimetype: "application/pdf".to_string(),
            nivel_sigilo: 1,
            hash_sha256: "abc123".to_string(),
            descricao: "Petição Inicial — Ação nº 1º & <cópia>".to_string(),
            bytes: SecretBytes::new(pdf.to_vec()),
            signature: None,
        };
        let soap = build_entregar_manifestacao_soap(&MniManifestacaoRequest {
            id_manifestante: None,
            senha_manifestante: None,
            numero_processo: "00012343220235020001",
            data_envio: "20261222143948",
            documents: &[doc],
        });
        let xml = soap.as_str().expect("utf8");
        assert!(xml.contains(NS_SERVICE));
        assert!(xml.contains(NS_TYPES));
        assert!(xml.contains(NS_INTER));
        assert!(xml.contains("<tip:numeroProcesso>00012343220235020001</tip:numeroProcesso>"));
        assert!(xml.contains("tipoDocumento=\"13\""));
        assert!(xml.contains("nivelSigilo=\"1\""));
        assert!(xml.contains("descricao=\"Petição Inicial — Ação nº 1º &amp; &lt;cópia&gt;\""));
        let expected_b64 = base64::engine::general_purpose::STANDARD.encode(pdf);
        assert!(xml.contains(&format!("<inter:conteudo>{expected_b64}</inter:conteudo>")));
        assert!(xml.contains("<tip:dataEnvio>20261222143948</tip:dataEnvio>"));
    }

    #[test]
    fn parses_success_fault_missing_protocol_and_captcha_replies() {
        let pdf_b64 = base64::engine::general_purpose::STANDARD.encode(b"%PDF-1.4\n%%EOF\n");
        let ok_xml = format!(
            "<soap:Envelope xmlns:soap=\"{NS_SOAP}\"><soap:Body>\
             <ser:entregarManifestacaoProcessualResposta xmlns:ser=\"{NS_SERVICE}\" xmlns:tip=\"{NS_TYPES}\">\
             <tip:sucesso>true</tip:sucesso><tip:mensagem>Protocolado com êxito</tip:mensagem>\
             <tip:protocoloRecebimento>PROT-2026-0099</tip:protocoloRecebimento>\
             <tip:dataOperacao>20261222143948</tip:dataOperacao>\
             <tip:recibo>{pdf_b64}</tip:recibo>\
             </ser:entregarManifestacaoProcessualResposta></soap:Body></soap:Envelope>"
        );
        let parsed = parse_entregar_manifestacao_reply(ok_xml.as_bytes()).expect("ok");
        assert_eq!(parsed.protocol_number, "PROT-2026-0099");
        assert!(parsed.receipt_pdf.starts_with(b"%PDF-"));

        let missing_proto = ok_xml.replace("PROT-2026-0099", "   ");
        assert_eq!(
            parse_entregar_manifestacao_reply(missing_proto.as_bytes()).unwrap_err(),
            MniTransportError::MissingProtocolNumber
        );

        let fault = "<soap:Envelope><soap:Body><soap:Fault><faultstring>Erro</faultstring></soap:Fault></soap:Body></soap:Envelope>";
        assert_eq!(
            parse_entregar_manifestacao_reply(fault.as_bytes()).unwrap_err(),
            MniTransportError::Fault("mni_soap_fault")
        );

        let captcha = "<html><body><div class=\"g-recaptcha\"></div></body></html>";
        assert_eq!(
            parse_entregar_manifestacao_reply(captcha.as_bytes()).unwrap_err(),
            MniTransportError::CaptchaOrBlock
        );
    }
}
