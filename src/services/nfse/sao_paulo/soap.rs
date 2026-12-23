//! SOAP wrapping of the city's messages. Version and element names live only here.
//!
//! The manual (v3.4.2) states SOAP 1.2 on p. 12 and shows the wrappers on pp. 58-63 and 74. ActaZ never
//! called the real address, so the version still has to be proven there.

use roxmltree::Document;

use crate::services::nfse::provider::NfseTransportError;
use crate::services::nfse::xml::escape_xml;

const CITY_NAMESPACE: &str = "http://www.prefeitura.sp.gov.br/nfe";
const SOAP_NAMESPACE: &str = "http://www.w3.org/2003/05/soap-envelope";
const SCHEMA_VERSION: &str = "2";

pub(super) fn content_type(action: &str) -> String {
    format!("application/soap+xml; charset=utf-8; action=\"{action}\"")
}

pub(super) fn envelope(request_element: &str, message: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?><soap12:Envelope xmlns:soap12=\"{SOAP_NAMESPACE}\"><soap12:Body><{request_element} xmlns=\"{CITY_NAMESPACE}\"><VersaoSchema>{SCHEMA_VERSION}</VersaoSchema><MensagemXML>{}</MensagemXML></{request_element}></soap12:Body></soap12:Envelope>",
        escape_xml(message)
    )
}

/// Takes the city's message out of the SOAP reply. Anything but exactly one `RetornoXML` is unclear.
pub(super) fn reply_message(body: Vec<u8>) -> Result<String, NfseTransportError> {
    let unreadable = |what: &str| NfseTransportError::Ambiguous(format!("SOAP reply {what}"));
    let text = String::from_utf8(body).map_err(|_| unreadable("is not UTF-8"))?;
    let doc = Document::parse(text.trim_start_matches('\u{feff}').trim()).map_err(|_| unreadable("is not XML"))?;
    let mut messages = doc
        .descendants()
        .filter(|node| node.is_element() && node.tag_name().name() == "RetornoXML");
    let (Some(node), None) = (messages.next(), messages.next()) else {
        return Err(unreadable("has no single RetornoXML"));
    };
    let message: String = node.children().filter_map(|child| child.text()).collect();
    if message.trim().is_empty() {
        return Err(unreadable("has an empty RetornoXML"));
    }
    Ok(message.trim().to_owned())
}
