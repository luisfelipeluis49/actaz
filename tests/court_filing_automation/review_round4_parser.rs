//! Independent-review follow-up parser & salvage tests for #457 (findings 2, 7a, 8, small #1 & #3).

use app::services::court_filing::{
    MniTransportError, parse_entregar_manifestacao_http_reply, parse_entregar_manifestacao_reply,
};
use base64::Engine;
use laravel::testing::prelude::*;

const NS_SOAP: &str = "http://schemas.xmlsoap.org/soap/envelope/";
const NS_SER: &str = "http://www.cnj.jus.br/servico-intercomunicacao-2.2.2/";
const NS_TIP: &str = "http://www.cnj.jus.br/tipos-servico-intercomunicacao-2.2.2";

#[laravel::test]
async fn parser_salvages_after_zero_fault_unknown_wrapper_comments_and_cut_multipart(
    _app: Application,
) -> laravel::Result<()> {
    assert_zero_then_real_and_fault_and_wrapper_salvaged();
    assert_xml_comments_and_unrecognized_sucesso_classified();
    assert_cut_soap_not_captcha_and_cut_multipart_utf16_base64_salvaged();
    Ok(())
}

fn assert_zero_then_real_and_fault_and_wrapper_salvaged() {
    let zero_then_real = soap_reply(
        "<tip:sucesso>false</tip:sucesso>\
         <tip:protocoloRecebimento>0</tip:protocoloRecebimento>\
         <tip:protocoloRecebimento>PROT-AFTER-ZERO-2</tip:protocoloRecebimento>",
    );
    assert_unconfirmed_proto(&zero_then_real, "unreadable_court_reply", "PROT-AFTER-ZERO-2");

    let fault_detail = format!(
        "<soap:Envelope xmlns:soap=\"{NS_SOAP}\"><soap:Body><soap:Fault>\
         <faultstring>Erro interno</faultstring>\
         <detail><protocoloRecebimento>PROT-IN-FAULT-7</protocoloRecebimento></detail>\
         </soap:Fault></soap:Body></soap:Envelope>"
    );
    assert_unconfirmed_proto(&fault_detail, "mni_soap_fault", "PROT-IN-FAULT-7");

    let unknown_wrapper = format!(
        "<soap:Envelope xmlns:soap=\"{NS_SOAP}\"><soap:Body>\
         <other:customResp xmlns:other=\"http://court.example/x\">\
         <other:protocoloRecebimento>PROT-WRAP-8</other:protocoloRecebimento>\
         </other:customResp></soap:Body></soap:Envelope>"
    );
    assert_unconfirmed_proto(&unknown_wrapper, "unreadable_court_reply", "PROT-WRAP-8");
}

fn assert_xml_comments_and_unrecognized_sucesso_classified() {
    let missing_sucesso = soap_reply("<tip:mensagem>Sem campo sucesso</tip:mensagem>");
    assert_eq!(
        parse_entregar_manifestacao_reply(missing_sucesso.as_bytes()).unwrap_err(),
        MniTransportError::FaultWithMessage {
            code: "unrecognized_court_status",
            court_message: "Sem campo sucesso".to_string(),
        }
    );

    let comment_in_proto = soap_reply(
        "<tip:sucesso>true</tip:sucesso>\
         <tip:protocoloRecebimento>12<!--x-->34</tip:protocoloRecebimento>",
    );
    assert_eq!(
        parse_entregar_manifestacao_reply(comment_in_proto.as_bytes()).unwrap_err(),
        MniTransportError::UnreadableReply
    );

    let comment_in_sucesso = soap_reply(
        "<tip:sucesso><!--x-->true</tip:sucesso>\
         <tip:protocoloRecebimento>PROT-CMT-TRUE-1</tip:protocoloRecebimento>",
    );
    assert_unconfirmed_proto(&comment_in_sucesso, "unreadable_court_reply", "PROT-CMT-TRUE-1");

    let comment_only_sucesso = soap_reply(
        "<tip:sucesso><!--true--></tip:sucesso>\
         <tip:protocoloRecebimento>PROT-CMT-ONLY-9</tip:protocoloRecebimento>",
    );
    assert_unconfirmed_proto(&comment_only_sucesso, "unreadable_court_reply", "PROT-CMT-ONLY-9");
}

fn assert_cut_soap_not_captcha_and_cut_multipart_utf16_base64_salvaged() {
    let cut_soap_cdata = format!(
        "<soap:Envelope xmlns:soap=\"{NS_SOAP}\"><soap:Body>\
         <tip:mensagem><![CDATA[<html><body>Aguarde"
    );
    assert_eq!(
        parse_entregar_manifestacao_reply(cut_soap_cdata.as_bytes()).unwrap_err(),
        MniTransportError::UnreadableReply
    );

    let ct = "multipart/related; boundary=\"b-cut\"; start=\"<root>\"";
    let utf16_xml = "<tip:protocoloRecebimento>PROT-MP-UTF16-1</tip:protocoloRecebimento><cut";
    let mut utf16_part = b"--b-cut\r\nContent-Type: application/xop+xml; charset=UTF-16LE\r\n\r\n\xFF\xFE".to_vec();
    for unit in utf16_xml.encode_utf16() {
        utf16_part.extend_from_slice(&unit.to_le_bytes());
    }
    let utf16_err = parse_entregar_manifestacao_http_reply(Some(ct), &utf16_part).unwrap_err();
    assert_matches_unconfirmed(utf16_err, "PROT-MP-UTF16-1");

    let b64_xml = base64::engine::general_purpose::STANDARD
        .encode("<tip:protocoloRecebimento>PROT-MP-B64-2</tip:protocoloRecebimento><cut");
    let b64_part = format!(
        "--b-cut\r\nContent-Type: application/xop+xml\r\nContent-Transfer-Encoding: base64\r\n\r\n{}",
        &b64_xml[..b64_xml.len() - 1]
    );
    let b64_err = parse_entregar_manifestacao_http_reply(Some(ct), b64_part.as_bytes()).unwrap_err();
    assert_matches_unconfirmed(b64_err, "PROT-MP-B64-2");
}

fn assert_unconfirmed_proto(xml: &str, expected_code: &'static str, expected_proto: &str) {
    let err = parse_entregar_manifestacao_reply(xml.as_bytes()).unwrap_err();
    assert_eq!(
        err,
        MniTransportError::HandoffWithProtocol {
            code: expected_code,
            protocol_number: expected_proto.to_string(),
            protocol_unconfirmed: true,
            secondary_protocol: None,
            court_message: None,
            filed_at: None,
        }
    );
}

fn assert_matches_unconfirmed(err: MniTransportError, expected_proto: &str) {
    match err {
        MniTransportError::HandoffWithProtocol {
            protocol_number,
            protocol_unconfirmed: true,
            ..
        } => assert_eq!(protocol_number, expected_proto),
        other => panic!("expected unconfirmed HandoffWithProtocol({expected_proto}), got {other:?}"),
    }
}

fn soap_reply(inner: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
         <soap:Envelope xmlns:soap=\"{NS_SOAP}\"><soap:Body>\
         <ser:entregarManifestacaoProcessualResposta xmlns:ser=\"{NS_SER}\" xmlns:tip=\"{NS_TIP}\">\
         {inner}</ser:entregarManifestacaoProcessualResposta></soap:Body></soap:Envelope>"
    )
}
