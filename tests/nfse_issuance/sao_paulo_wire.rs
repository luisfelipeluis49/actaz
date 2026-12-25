//! Every kind of answer the city can give, played on this machine, and the two barriers in front of real
//! notes: the test mode and `NFSE_PRODUCTION_RELEASED` (#439, #459).

use std::time::Duration;

use app::services::certificates::LoadedA1Certificate;
use app::services::nfse::provider::{
    CancelNfseOutcome, CancelNfseRequest, EmitDpsOutcome, EmitDpsRequest, NfseEnvironment, NfseProvider,
    NfseTransportError, QueryCancellationOutcome, QueryCancellationRequest, QueryDpsOutcome, QueryDpsRequest,
};
use app::services::nfse::sao_paulo::SaoPauloNfseProvider;

use super::lifecycle_and_http::TEST_CNPJ;
use super::sao_paulo_city::{
    CANCEL, LOOKUP, MockCity, Note, Reply, SEND, TEST_SEND, cancel_accepted, cancel_refused, found, issued_key,
    lookup_refused, lot_accepted, lot_alert, lot_refused, lot_reply, not_found, not_found_beside, signed_lot,
    test_certificate,
};

type Emitted = Result<EmitDpsOutcome, NfseTransportError>;
type Found = Result<QueryDpsOutcome, NfseTransportError>;
type Cancelled = Result<CancelNfseOutcome, NfseTransportError>;

const REAL: NfseEnvironment = NfseEnvironment::Producao;
const TEST: NfseEnvironment = NfseEnvironment::Homologacao;
/// An answer without a code that still settles nothing.
const UNCLEAR: &str = "unclear:SEM_CONFIRMACAO";
/// The city answered with a note that ActaZ cannot read, choose or match, without or with its number.
const SEEN: &str = "unclear:NOTA_LOCALIZADA";
const SEEN_321: &str = "unclear:NOTA_LOCALIZADA nº 321";

async fn emit(provider: &SaoPauloNfseProvider, environment: NfseEnvironment, cert: &LoadedA1Certificate) -> Emitted {
    let (id, xml) = signed_lot(environment, cert);
    provider
        .emit_dps(EmitDpsRequest {
            environment,
            dps_id: &id,
            signed_xml: &xml,
            cert,
        })
        .await
}

async fn look_up(provider: &SaoPauloNfseProvider, environment: NfseEnvironment, cert: &LoadedA1Certificate) -> Found {
    let (id, _) = signed_lot(environment, cert);
    provider
        .query_by_dps_id(QueryDpsRequest {
            environment,
            dps_id: &id,
            issuer_cnpj: TEST_CNPJ,
            issuer_im: None,
            document_series: "00001",
            document_number: 1,
            cert,
        })
        .await
}

async fn cancel(
    provider: &SaoPauloNfseProvider,
    environment: NfseEnvironment,
    cert: &LoadedA1Certificate,
) -> Cancelled {
    let (id, _) = signed_lot(environment, cert);
    provider
        .cancel_nfse(CancelNfseRequest {
            environment,
            dps_id: &id,
            access_key: None,
            nfse_number: Some("321"),
            issuer_cnpj: TEST_CNPJ,
            issuer_im: None,
            reason_code: "1",
            reason_text: "Erro de preenchimento identificado",
            event_at_iso: "2027-03-05T15:00:00-03:00",
            cert,
        })
        .await
}

async fn look_up_cancellation(
    provider: &SaoPauloNfseProvider,
    environment: NfseEnvironment,
    cert: &LoadedA1Certificate,
) -> Result<QueryCancellationOutcome, NfseTransportError> {
    let (id, _) = signed_lot(environment, cert);
    provider
        .query_cancellation_event(QueryCancellationRequest {
            environment,
            dps_id: &id,
            access_key: None,
            nfse_number: Some("321"),
            issuer_cnpj: TEST_CNPJ,
            issuer_im: None,
            cert,
        })
        .await
}

/// `unclear:<code>` with the number of the note when the city named one, `ambiguous`, `timeout` or `config`, after `not sent, ` when the lot never left; a clear
/// answer names itself.
fn error_name(error: &NfseTransportError) -> String {
    match error {
        NfseTransportError::UnclearReply { code, number, .. } => {
            let number = number.as_ref().map(|number| format!(" nº {number}"));
            format!("unclear:{code}{}", number.unwrap_or_default())
        }
        NfseTransportError::Ambiguous(_) => "ambiguous".to_owned(),
        NfseTransportError::Timeout => "timeout".to_owned(),
        NfseTransportError::Config(_) => "config".to_owned(),
        NfseTransportError::NotSent(cause) => format!("not sent, {}", error_name(cause)),
    }
}

fn emit_name(result: &Emitted) -> String {
    match result {
        Ok(EmitDpsOutcome::Authorized(note)) => format!("note:{}", note.nfse_number.as_deref().unwrap_or("?")),
        Ok(EmitDpsOutcome::ValidatedOnly { .. }) => "validated".to_owned(),
        Ok(EmitDpsOutcome::Rejected { code, .. }) => format!("refused:{code}"),
        Err(error) => error_name(error),
    }
}

/// What the city answers to a sent lot, and to the lookup after it, with the result expected from ActaZ.
type LotCase = (&'static str, Vec<Reply>, &'static str);

fn settled_answers() -> Vec<LotCase> {
    let confirmed = vec![lot_accepted(1, 321), found(&[Note::default()])];
    vec![
        ("accepted", confirmed, "note:321"),
        ("refusal", vec![lot_refused(&["1206"])], "refused:1206"),
        ("two refusals", vec![lot_refused(&["225", "317"])], "refused:225"),
    ]
}

fn unclear_answers() -> Vec<LotCase> {
    let other_note = Note {
        number: 999,
        ..Note::default()
    };
    let replaced = lot_alert("217") + &issued_key(1, 321);
    let replaced_only = lot_reply(true, &lot_alert("217"));
    let mixed = lot_refused(&["1206", "9999"]);
    let refused_with_note = lot_reply(false, &issued_key(1, 321));
    let accepted = || lot_accepted(1, 321);
    vec![
        ("unknown code", vec![lot_refused(&["9999"])], "unclear:9999"),
        ("refusal beside an unknown code", vec![mixed], "unclear:1206"),
        ("repeated RPS", vec![lot_refused(&["215"])], "unclear:215"),
        ("refusal that still names a note", vec![refused_with_note], SEEN_321),
        ("earlier note replaced", vec![lot_reply(true, &replaced)], SEEN_321),
        ("replaced without a number", vec![replaced_only], SEEN),
        ("success without a note", vec![lot_reply(true, "")], UNCLEAR),
        ("note of another RPS", vec![lot_accepted(2, 321)], SEEN_321),
        ("lookup finds nothing", vec![accepted(), not_found()], SEEN_321),
        ("lookup finds another", vec![accepted(), found(&[other_note])], SEEN_321),
        ("lookup fails", vec![accepted(), Reply::Http(503)], SEEN_321),
    ]
}

fn unreadable_answers() -> Vec<LotCase> {
    let text = Reply::Body("service unavailable".to_owned());
    let open_tag = Reply::Message("<RetornoEnvioLoteRPS>".to_owned());
    vec![
        ("server error", vec![Reply::Http(500)], "ambiguous"),
        ("not XML", vec![text], "ambiguous"),
        ("no city message", vec![Reply::Body("<a/>".to_owned())], "ambiguous"),
        ("another message", vec![found(&[Note::default()])], "ambiguous"),
        ("unreadable message", vec![open_tag], "ambiguous"),
        ("cut answer", vec![cut(lot_accepted(1, 321))], "ambiguous"),
    ]
}

/// Only a clear refusal with known codes counts as refused, and only a confirmed note as issued.
#[tokio::test]
async fn every_answer_to_a_sent_lot_is_read_for_what_it_proves() {
    let (pfx, cert) = test_certificate().await;
    let cases = [settled_answers(), unclear_answers(), unreadable_answers()].concat();
    for (what, replies, expected) in cases {
        let expected_calls = &[LOOKUP, SEND, LOOKUP][..=replies.len()];
        let city = MockCity::start(&pfx, [vec![not_found()], replies].concat()).await;
        let result = emit(&city.released(), REAL, &cert).await;
        assert_eq!(emit_name(&result), expected, "{what}");
        assert_eq!(city.actions(), expected_calls, "{what}");
    }
}

fn cut(reply: Reply) -> Reply {
    match reply {
        Reply::Message(message) => Reply::Cut(message),
        other => other,
    }
}

#[tokio::test]
async fn a_silent_city_is_a_timeout() {
    let (pfx, cert) = test_certificate().await;
    let city = MockCity::start(&pfx, vec![not_found(), Reply::Silence]).await;
    let provider = city.released_with_timeout(Duration::from_secs(2));
    let result = emit(&provider, REAL, &cert).await;
    assert_eq!(emit_name(&result), "timeout");
}

/// A resent RPS can make the city replace the earlier note, so an existing note stops the sending.
#[tokio::test]
async fn an_existing_note_is_returned_instead_of_sending_the_rps_again() {
    let (pfx, cert) = test_certificate().await;
    let city = MockCity::start(&pfx, vec![found(&[Note::default()])]).await;
    assert_eq!(emit_name(&emit(&city.released(), REAL, &cert).await), "note:321");
    assert_eq!(city.actions(), [LOOKUP]);

    // An unclear lookup proves nothing, so nothing is sent either. When the city does have a note, the
    // result does not say "not sent": that would let the attempt be closed as harmless.
    let undated = Note {
        issued_at: "",
        ..Note::default()
    };
    let foreign = Note {
        rps_number: 2,
        ..Note::default()
    };
    for (reply, expected) in [
        (lookup_refused(&["9999"]), "not sent, unclear:9999"),
        (Reply::Http(503), "not sent, ambiguous"),
        (found(&[undated]), SEEN_321),
        (found(&[note(1, "N"), note(2, "N")]), SEEN),
        (found(&[note(1, "X")]), SEEN),
        (found(&[foreign]), SEEN),
        (not_found_beside(&note(1, "N")), SEEN),
        (cut(found(&[note(1, "N")])), "not sent, ambiguous"),
    ] {
        let city = MockCity::start(&pfx, vec![reply]).await;
        assert_eq!(emit_name(&emit(&city.released(), REAL, &cert).await), expected);
        assert_eq!(city.actions(), [LOOKUP]);
    }
}

fn note(number: u64, status: &'static str) -> Note {
    Note {
        number,
        status,
        ..Note::default()
    }
}

fn dated(rps_date: &'static str) -> Note {
    Note {
        rps_date,
        ..Note::default()
    }
}

fn priced(amount: &'static str) -> Note {
    Note {
        amount,
        ..Note::default()
    }
}

fn lookup_answers() -> Vec<(&'static str, Reply, &'static str)> {
    let undated = Note {
        issued_at: "",
        ..Note::default()
    };
    let foreign = Note {
        rps_number: 2,
        ..Note::default()
    };
    let mixed = lookup_refused(&["1106", "9999"]);
    vec![
        ("found", found(&[Note::default()]), "note:321"),
        ("not found", not_found(), "none"),
        ("empty success", found(&[]), UNCLEAR),
        ("not found beside another code", mixed, "unclear:1106"),
        ("note without a date", found(&[undated]), SEEN_321),
        (
            "note with an unreadable RPS date",
            found(&[dated("05/03/2027")]),
            SEEN_321,
        ),
        ("note without an RPS date", found(&[dated("")]), SEEN_321),
        ("note with an unreadable amount", found(&[priced("1.000,00")]), SEEN_321),
        ("note of another RPS", found(&[foreign]), SEEN),
        ("two valid notes", found(&[note(1, "N"), note(2, "N")]), SEEN),
        ("cancelled and valid", found(&[note(5, "C"), note(4, "N")]), "note:4"),
        ("only cancelled", found(&[note(4, "C"), note(5, "C")]), "note:5"),
        ("unknown status", found(&[note(4, "X")]), SEEN),
        ("cut answer", cut(not_found()), "ambiguous"),
    ]
}

#[tokio::test]
async fn a_lookup_says_not_found_only_when_the_city_does() {
    let (pfx, cert) = test_certificate().await;
    for (what, reply, expected) in lookup_answers() {
        let city = MockCity::start(&pfx, vec![reply]).await;
        let name = match look_up(&city.released(), REAL, &cert).await {
            Ok(QueryDpsOutcome::Found(note)) => format!("note:{}", note.nfse_number.as_deref().unwrap_or("?")),
            Ok(QueryDpsOutcome::NotFound) => "none".to_owned(),
            Err(error) => error_name(&error),
        };
        assert_eq!(name, expected, "{what}");
    }
}

fn cancellation_answers() -> Vec<LotCase> {
    let accepted_then = |reply| vec![cancel_accepted(), reply];
    vec![
        ("confirmed", accepted_then(found(&[note(321, "C")])), "cancelled"),
        ("still valid", accepted_then(found(&[note(321, "N")])), UNCLEAR),
        ("note missing", accepted_then(not_found()), UNCLEAR),
        ("another note", accepted_then(found(&[note(322, "C")])), UNCLEAR),
        ("refusal", vec![cancel_refused(&["1305"])], "refused:1305"),
        ("failed halfway", vec![cancel_refused(&["1304"])], "unclear:1304"),
        ("issue refusal code", vec![cancel_refused(&["225"])], "unclear:225"),
        ("server error", vec![Reply::Http(500)], "ambiguous"),
    ]
}

#[tokio::test]
async fn a_cancellation_counts_only_when_the_note_itself_says_so() {
    let (pfx, cert) = test_certificate().await;
    for (what, replies, expected) in cancellation_answers() {
        let city = MockCity::start(&pfx, replies).await;
        let name = match cancel(&city.released(), REAL, &cert).await {
            Ok(CancelNfseOutcome::Cancelled { .. }) => "cancelled".to_owned(),
            Ok(CancelNfseOutcome::Rejected { code, .. }) => format!("refused:{code}"),
            Err(error) => error_name(&error),
        };
        assert_eq!(name, expected, "{what}");
        assert_eq!(city.actions()[0], CANCEL);
    }
}

#[tokio::test]
async fn a_cancellation_lookup_reads_the_status_of_the_note() {
    let (pfx, cert) = test_certificate().await;
    let replies = ["N", "C", "E"].map(|status| found(&[note(321, status)]));
    let city = MockCity::start(&pfx, replies.to_vec()).await;
    let provider = city.released();
    let valid = look_up_cancellation(&provider, REAL, &cert).await;
    assert!(matches!(valid, Ok(QueryCancellationOutcome::NotFound)));
    let cancelled = look_up_cancellation(&provider, REAL, &cert).await;
    assert!(matches!(cancelled, Ok(QueryCancellationOutcome::Cancelled { .. })));
    let lost = look_up_cancellation(&provider, REAL, &cert).await;
    assert!(matches!(lost, Err(NfseTransportError::UnclearReply { .. })));
}

/// The test operation shares the address of the real ones, so nothing else may leave in test mode, even
/// from the provider whose real operations are open.
#[tokio::test]
async fn test_mode_reaches_only_the_validation_operation() {
    let (pfx, cert) = test_certificate().await;
    for released in [false, true] {
        let replies = vec![
            lot_reply(true, &lot_alert("208")),
            lot_refused(&["1206"]),
            lot_refused(&["9999"]),
        ];
        let city = MockCity::start(&pfx, replies).await;
        let provider = if released { city.released() } else { city.unreleased() };
        let valid = emit(&provider, TEST, &cert).await;
        let Ok(EmitDpsOutcome::ValidatedOnly { summary, .. }) = valid else {
            panic!("the test mode never returns a note");
        };
        assert!(summary.contains("Nenhuma nota foi criada") && summary.contains("Alerta 208"));
        assert_eq!(emit_name(&emit(&provider, TEST, &cert).await), "refused:1206");
        assert_eq!(emit_name(&emit(&provider, TEST, &cert).await), "unclear:9999");
        let lookup = look_up(&provider, TEST, &cert).await;
        assert!(matches!(lookup, Ok(QueryDpsOutcome::NotFound)));
        let cancelled = cancel(&provider, TEST, &cert).await;
        assert!(matches!(cancelled, Err(NfseTransportError::Config(_))));
        let event = look_up_cancellation(&provider, TEST, &cert).await;
        assert!(matches!(event, Err(NfseTransportError::Config(_))));
        assert_eq!(city.actions(), [TEST_SEND; 3]);
    }
}

/// The test operation creates no note, and its reply may carry a key all the same (manual, pp. 60 and 61). ActaZ then
/// repeats the number and does not say that no note exists.
#[tokio::test]
async fn a_test_reply_that_names_a_note_is_never_called_empty() {
    let (pfx, cert) = test_certificate().await;
    let city = MockCity::start(&pfx, vec![lot_accepted(1, 321)]).await;
    let Ok(EmitDpsOutcome::ValidatedOnly {
        summary, names_a_note, ..
    }) = emit(&city.unreleased(), TEST, &cert).await
    else {
        panic!("a valid lot stays a validation");
    };
    assert!(names_a_note && summary.contains("cita a nota nº 321"), "{summary}");
    assert!(!summary.contains("Nenhuma nota"), "{summary}");
}

/// The stored note is cut out of the reply and must still mean the same: a prefix or a default namespace declared
/// on an outer element goes with it, and one of the note's own is not declared twice.
#[tokio::test]
async fn a_note_keeps_the_namespaces_declared_outside_it() {
    let (pfx, cert) = test_certificate().await;
    let plain = Note::default().xml();
    let own = plain.replacen(
        "<NFe xmlns=\"\">",
        "<NFe a = '1' xmlns:n=\"urn:inner\"><n:Extra n:b=\"2\"/><c:Extra/>",
        1,
    );
    let reply = |note: &str| {
        Reply::Message(format!(
            "<RetornoConsulta xmlns=\"urn:city\" xmlns:c=\"urn:a&amp;b\" xmlns:n=\"urn:outer\"><Cabecalho><Sucesso>true</Sucesso></Cabecalho>{note}</RetornoConsulta>"
        ))
    };
    for (note, start) in [
        (
            own.as_str(),
            "<NFe xmlns=\"urn:city\" xmlns:c=\"urn:a&amp;b\" a = '1' xmlns:n=\"urn:inner\">",
        ),
        (
            plain.as_str(),
            "<NFe xmlns:c=\"urn:a&amp;b\" xmlns:n=\"urn:outer\" xmlns=\"\">",
        ),
    ] {
        let city = MockCity::start(&pfx, vec![reply(note)]).await;
        let Ok(QueryDpsOutcome::Found(stored)) = look_up(&city.released(), REAL, &cert).await else {
            panic!("the note is readable");
        };
        assert!(stored.xml.starts_with(start), "{}", &stored.xml[..160]);
        let (_, sent_rest) = note.split_once('>').expect("start tag");
        assert!(stored.xml.ends_with(sent_rest), "only the start tag changes");
        roxmltree::Document::parse(&stored.xml).expect("a document of its own");
    }
    // The usual reply declares nothing that the note lacks, so not one byte changes.
    let city = MockCity::start(&pfx, vec![found(&[Note::default()])]).await;
    let Ok(QueryDpsOutcome::Found(stored)) = look_up(&city.released(), REAL, &cert).await else {
        panic!("the note is readable");
    };
    assert_eq!(stored.xml, plain);
}

/// The last barrier: the provider a firm gets refuses to create or cancel before it connects.
#[tokio::test]
async fn real_notes_are_refused_before_connecting_until_released() {
    let (pfx, cert) = test_certificate().await;
    let city = MockCity::start(&pfx, vec![not_found()]).await;
    let provider = city.unreleased();
    let sent = emit(&provider, REAL, &cert).await;
    assert!(matches!(sent, Err(NfseTransportError::Config(_))));
    let cancelled = cancel(&provider, REAL, &cert).await;
    assert!(matches!(cancelled, Err(NfseTransportError::Config(_))));
    assert!(city.calls().is_empty(), "nothing may reach the city");
    // Looking a note up creates nothing, so it stays possible.
    let lookup = look_up(&provider, REAL, &cert).await;
    assert!(matches!(lookup, Ok(QueryDpsOutcome::NotFound)));
}

#[test]
fn the_barrier_opens_only_for_this_machine() {
    let open =
        |url: &str| SaoPauloNfseProvider::released_for_loopback(url, Vec::new(), Duration::from_secs(1)).is_some();
    assert!(open("https://localhost:9/lotenfe.asmx"));
    assert!(open("https://127.0.0.1:9/"));
    for url in [
        "https://nfews.prefeitura.sp.gov.br/lotenfe.asmx",
        "https://localhost@nfews.prefeitura.sp.gov.br/lotenfe.asmx",
        "https://localhost.prefeitura.sp.gov.br/",
        "https://127.0.0.1.example.test/",
        "localhost",
    ] {
        assert!(!open(url), "{url}");
    }
}
