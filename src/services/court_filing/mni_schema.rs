//! Official CNJ MNI 2.2.2 SOAP 1.1 request builder (#436, #457, ADR 0079).
//!
//! Schema sources (accessed 2026-12-25, all linked from `https://www.cnj.jus.br/versao-2-2-2-07-07-2014/`;
//! `scripts/mni-xsd-check.py` validates our request fixture against the official files):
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
//!     `documento+`, `dataEnvio`, `parametros*`
//!   - `tipoDocumento`: attributes `idDocumento?`, `idDocumentoVinculado?`,
//!     `tipoDocumento` (required TPU code), `mimetype?`, `nivelSigilo?` (0=público, 1=segredo de justiça),
//!     `hash?`, `descricao?`, `tipoDocumentoLocal?`;
//!     child sequence: `conteudo?` (`base64Binary`), `assinatura*` (`tipoAssinatura`), `outroParametro*`,
//!     one element of another namespace, `documentoVinculado*`
//!   - `tipoAssinatura/@algoritmoHash`: the digest algorithm ("Recomenda-se o tipo SHA-256")
//!   - `tipoEntregarManifestacaoProcessualResposta` sequence:
//!     `sucesso`, `mensagem`, `protocoloRecebimento`, `dataOperacao` (`AAAAMMDDHHMMSS`), `recibo?` (`base64Binary`)

use base64::Engine;
use laravel::time::Timestamp;

use crate::services::court_filing::credentials::SecretBytes;
use crate::services::court_filing::mni_cert::DetachedDocumentSignature;
pub use crate::services::court_filing::mni_reply::{
    NS_XOP, parse_entregar_manifestacao_http_reply, parse_entregar_manifestacao_reply,
};

pub const MNI_SOAP_ACTION: &str = "http://www.cnj.jus.br/servico-intercomunicacao-2.2.2/entregarManifestacaoProcessual";
pub const NS_SOAP: &str = "http://schemas.xmlsoap.org/soap/envelope/";
pub const NS_SERVICE: &str = "http://www.cnj.jus.br/servico-intercomunicacao-2.2.2/";
pub const NS_TYPES: &str = "http://www.cnj.jus.br/tipos-servico-intercomunicacao-2.2.2";
pub const NS_INTER: &str = "http://www.cnj.jus.br/intercomunicacao-2.2.2";

const SAO_PAULO_TZ: &str = "America/Sao_Paulo";

pub struct MniDocumentPayload {
    pub id_documento: String,
    pub id_documento_vinculado: Option<String>,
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

/// Owned payload moved onto `tokio::task::spawn_blocking` for CPU-intensive base64/SOAP encoding (#457).
pub struct OwnedMniManifestacaoRequest {
    pub id_manifestante: Option<String>,
    pub senha_manifestante: Option<SecretBytes>,
    pub numero_processo: String,
    pub data_envio: String,
    pub documents: Vec<MniDocumentPayload>,
}

/// Builds a CNJ MNI 2.2.2 SOAP envelope off the async runtime via `spawn_blocking` and zeroizes
/// the owned document buffers immediately after serialization (#457).
pub async fn build_entregar_manifestacao_soap_async(
    req: OwnedMniManifestacaoRequest,
) -> Result<SecretBytes, &'static str> {
    tokio::task::spawn_blocking(move || {
        let soap = build_entregar_manifestacao_soap(&MniManifestacaoRequest {
            id_manifestante: req.id_manifestante.as_deref(),
            senha_manifestante: req.senha_manifestante.as_ref(),
            numero_processo: &req.numero_processo,
            data_envio: &req.data_envio,
            documents: &req.documents,
        });
        drop(req);
        soap
    })
    .await
    .map_err(|_| "mni_soap_build_failed")
}

/// `tipoAssinatura/@algoritmoHash` names the digest, not the signature algorithm, and the schema recommends
/// this value.
pub const MNI_HASH_ALGORITHM: &str = "SHA-256";

/// Maps ActaZ attachment roles to the codes of the national table "Documentos processuais" (TPU, Res. CNJ 46),
/// version of 05/11/2026 on `https://www.cnj.jus.br/sgt/versoes.php?tipo_tabela=D`, read on 2026-12-25.
///
/// TODO(homologation): a court may accept only part of the national table, or ask for a `tipoDocumentoLocal`.
pub fn tpu_document_code(role: &str) -> &'static str {
    match role {
        "petition" => "37",    // Petição
        "procuracao" => "99",  // Instrumento de Procuração
        "guia" => "94",        // Guia
        "evidence" => "14519", // Documento de Comprovação
        _ => "106",            // Outros Documentos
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
    xml.push_str("<tip:documento idDocumento=\"");
    xml.push_str(&xml_escape_attr(&doc.id_documento));
    xml.push('"');
    if let Some(ref linked) = doc.id_documento_vinculado {
        xml.push_str(" idDocumentoVinculado=\"");
        xml.push_str(&xml_escape_attr(linked));
        xml.push('"');
    }
    xml.push_str(&format!(
        " tipoDocumento=\"{}\" mimetype=\"{}\" nivelSigilo=\"{}\" hash=\"{}\" descricao=\"{}\">",
        xml_escape_attr(doc.tipo_documento),
        xml_escape_attr(&doc.mimetype),
        doc.nivel_sigilo,
        xml_escape_attr(&doc.hash_sha256),
        xml_escape_attr(&doc.descricao),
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
        xml_escape_attr(&sig.signature_b64),
        xml_escape_attr(&sig.signed_at_mni),
        xml_escape_attr(&sig.cert_chain_pem),
        MNI_HASH_ALGORITHM,
    ));
}

/// XML 1.0 §2.2 valid `Char` predicate (rejects disallowed control characters like `\0`, `\x0B`, `\x0C`).
pub fn is_valid_xml_char(ch: char) -> bool {
    matches!(
        ch as u32,
        0x09 | 0x0A | 0x0D | 0x20..=0xD7FF | 0xE000..=0xFFFD | 0x10000..=0x10FFFF
    )
}

pub fn strip_invalid_xml_chars(input: &str) -> String {
    input.chars().filter(|&ch| is_valid_xml_char(ch)).collect()
}

/// Escapes XML element text content and removes characters disallowed by XML 1.0 §2.2.
pub fn xml_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars().filter(|&c| is_valid_xml_char(c)) {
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

/// Escapes XML attribute values, stripping disallowed XML 1.0 control characters and encoding
/// `\n`, `\r`, and `\t` as numeric character references so line breaks survive XML 1.0 §3.3.3
/// attribute-value normalization (essential for PEM `cadeiaCertificado`).
pub fn xml_escape_attr(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars().filter(|&c| is_valid_xml_char(c)) {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\n' => out.push_str("&#10;"),
            '\r' => out.push_str("&#13;"),
            '\t' => out.push_str("&#9;"),
            _ => out.push(ch),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::court_filing::mni_send::MniTransportError;

    #[test]
    fn datetime_roundtrips_in_sao_paulo_format() {
        let ts = parse_mni_datetime("20261222143948").expect("parse");
        assert_eq!(format_mni_datetime(ts), "20261222143948");
        assert!(parse_mni_datetime("2026-12-22").is_none());
        assert!(parse_mni_datetime("20261399999999").is_none());
    }

    fn sample_doc(pem: &str) -> MniDocumentPayload {
        MniDocumentPayload {
            id_documento: "1".to_string(),
            id_documento_vinculado: None,
            tipo_documento: tpu_document_code("petition"),
            mimetype: "application/pdf".to_string(),
            nivel_sigilo: 1,
            hash_sha256: "abc123".to_string(),
            descricao: "Petição\x00 Inicial\x0B — Ação nº 1º & <cópia>\x1F".to_string(),
            bytes: SecretBytes::new(b"%PDF-1.4\n%%EOF\n".to_vec()),
            signature: Some(DetachedDocumentSignature {
                signature_b64: "U0lH".to_string(),
                signed_at_mni: "20261222143948".to_string(),
                cert_chain_pem: pem.to_string(),
            }),
        }
    }

    #[test]
    fn builds_official_mni_222_envelope_preserves_pem_newlines_and_strips_xml_control_chars() {
        let pem = "-----BEGIN CERTIFICATE-----\nLINE1\nLINE2\n-----END CERTIFICATE-----\n";
        let doc = sample_doc(pem);
        let soap = build_entregar_manifestacao_soap(&MniManifestacaoRequest {
            id_manifestante: None,
            senha_manifestante: None,
            numero_processo: "00012343220235020001",
            data_envio: "20261222143948",
            documents: &[doc],
        });
        let xml = soap.as_str().expect("utf8");
        assert!(xml.contains("cadeiaCertificado=\"-----BEGIN CERTIFICATE-----&#10;LINE1&#10;"));
        let parsed = roxmltree::Document::parse(xml).expect("well-formed XML");
        let doc_node = parsed
            .descendants()
            .find(|n| n.tag_name().name() == "documento")
            .unwrap();
        assert_eq!(
            doc_node.attribute("descricao"),
            Some("Petição Inicial — Ação nº 1º & <cópia>")
        );
        let sig_node = parsed
            .descendants()
            .find(|n| n.tag_name().name() == "assinatura")
            .unwrap();
        assert_eq!(sig_node.attribute("cadeiaCertificado"), Some(pem));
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

        let fault = format!(
            "<soap:Envelope xmlns:soap=\"{NS_SOAP}\"><soap:Body>\
             <soap:Fault><faultstring>Erro</faultstring></soap:Fault></soap:Body></soap:Envelope>"
        );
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

    #[tokio::test]
    async fn async_soap_builder_matches_sync_output() {
        let pem = "-----BEGIN CERTIFICATE-----\nLINE1\n-----END CERTIFICATE-----\n";
        let sync_doc = sample_doc(pem);
        let sync_soap = build_entregar_manifestacao_soap(&MniManifestacaoRequest {
            id_manifestante: Some("12345678909"),
            senha_manifestante: None,
            numero_processo: "00012343220235020001",
            data_envio: "20261222143948",
            documents: &[sync_doc],
        });
        let async_soap = build_entregar_manifestacao_soap_async(OwnedMniManifestacaoRequest {
            id_manifestante: Some("12345678909".to_string()),
            senha_manifestante: None,
            numero_processo: "00012343220235020001".to_string(),
            data_envio: "20261222143948".to_string(),
            documents: vec![sample_doc(pem)],
        })
        .await
        .expect("async build");
        assert_eq!(sync_soap.as_slice(), async_soap.as_slice());
    }
}
