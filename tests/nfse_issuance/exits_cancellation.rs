//! Cancellation of a note whose answer is not clear: what is sent, what is said, and how a note that ended
//! in another way is recognised (#459).

use app::services::invoicing;
use app::services::nfse::{
    self, CancelNfseOutcome, CancellationOutcome, FakeNfseProvider, NfseDocumentSummary, NfseTransportError,
    QueryCancellationOutcome, install_test_provider_for_firm,
};
use laravel::crypt::Encrypted;
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::json;
use std::sync::Arc;

use super::exits::{current, five_minutes_later, issue, look_up, post, production_firm};
use super::lifecycle_and_http::NfseFixture;

const WHY: &str = "Erro de preenchimento identificado";
const REFUSED: &str = "Prazo municipal encerrado";

async fn request(fx: &NfseFixture) -> laravel::Result<(NfseDocumentSummary, CancellationOutcome)> {
    nfse::request_cancellation(fx.firm.id, fx.invoice_id, "1", WHY, &fx.admin).await
}

/// An authorized note whose cancellation was sent five minutes ago and never answered.
async fn unanswered_cancellation(fx: &NfseFixture, fake: &FakeNfseProvider) -> laravel::Result<()> {
    issue(fx, fake).await?;
    fake.push_cancel(Err(NfseTransportError::Timeout));
    let (doc, outcome) = request(fx).await?;
    assert_eq!(
        (doc.status.as_str(), outcome),
        ("cancelando", CancellationOutcome::NoReply)
    );
    assert_eq!(doc.rejection_code.as_deref(), Some("CANCELAMENTO_SEM_RESPOSTA"));
    five_minutes_later(fx.invoice_id).await
}

#[laravel::test]
async fn a_retry_whose_lookup_fails_stays_pending_and_sends_nothing(app: Application) -> laravel::Result<()> {
    let (fx, fake, _guard) = production_firm(&app).await?;
    unanswered_cancellation(&fx, &fake).await?;
    fake.push_cancel_query(Err(NfseTransportError::Timeout));
    let body = json!({ "reason_code": "1", "reason_text": WHY });
    let answer = post(&app, &fx, &fx.admin, "cancelamento", body).await;
    answer.assert_redirect();
    answer.assert_session_has("status", "A consulta sobre o cancelamento não teve uma resposta clara, então nenhum novo pedido foi enviado. Consulte o resultado em alguns minutos.");

    let doc = current(&fx).await?;
    assert_eq!(doc.status, "cancelando");
    assert_eq!(doc.rejection_code.as_deref(), Some("CONSULTA_SEM_RESPOSTA"));
    assert!(doc.is_stale, "a lookup does not start the wait again");
    assert_eq!(fake.recorded_cancels().len(), 1);
    assert_eq!(fake.recorded_cancel_queries().len(), 1);
    Ok(())
}

/// Both retries have looked the note up before either of them may send, so they claim the same revision.
#[laravel::test]
async fn two_retries_at_the_same_time_send_once(app: Application) -> laravel::Result<()> {
    let (fx, fake, guard) = production_firm(&app).await?;
    unanswered_cancellation(&fx, &fake).await?;
    drop(guard);
    let in_step = fake.clone().with_cancel_lookups_in_step(2);
    let _guard = install_test_provider_for_firm(fx.firm.id, Arc::new(in_step));
    let retry = || {
        let (firm_id, invoice_id, admin) = (fx.firm.id, fx.invoice_id, fx.admin.clone());
        laravel::task::spawn(async move { nfse::cancel_authorized(firm_id, invoice_id, "1", WHY, &admin).await })
    };
    let (one, other) = tokio::join!(retry(), retry());
    let results = [one.expect("retry"), other.expect("retry")];
    let (done, refused): (Vec<_>, Vec<_>) = results.into_iter().partition(Result::is_ok);
    assert_eq!((done.len(), refused.len()), (1, 1));
    let status = refused[0].as_ref().err().map(|error| error.status().as_u16());
    assert_eq!(status, Some(409));
    assert_eq!(fake.recorded_cancel_queries().len(), 2);
    assert_eq!(fake.recorded_cancels().len(), 2, "the first request and one retry");
    assert_eq!(current(&fx).await?.status, "cancelada");
    Ok(())
}

#[laravel::test]
async fn a_refusal_keeps_its_reason_until_it_is_confirmed(app: Application) -> laravel::Result<()> {
    let (fx, fake, _guard) = production_firm(&app).await?;
    issue(&fx, &fake).await?;
    fake.push_cancel(Ok(CancelNfseOutcome::Rejected {
        code: "E9999".to_owned(),
        message: REFUSED.to_owned(),
    }));
    fake.push_cancel_query(Err(NfseTransportError::Timeout));
    let (doc, outcome) = request(&fx).await?;
    assert_eq!(outcome, CancellationOutcome::RefusalUnconfirmed);
    assert_refusal_is_shown(&doc);

    five_minutes_later(fx.invoice_id).await?;
    for reply in [Err(NfseTransportError::Timeout), Ok(QueryCancellationOutcome::NotFound)] {
        fake.push_cancel_query(reply);
        assert_refusal_is_shown(&look_up(&fx).await?);
    }
    assert_eq!(fake.recorded_cancels().len(), 1);
    Ok(())
}

/// Nothing was sent by the retry, so the document still tells the story of the request that was refused.
#[laravel::test]
async fn a_retry_that_cannot_be_prepared_keeps_the_earlier_refusal(app: Application) -> laravel::Result<()> {
    let (fx, fake, _guard) = production_firm(&app).await?;
    issue(&fx, &fake).await?;
    fake.push_cancel(Ok(CancelNfseOutcome::Rejected {
        code: "E9999".to_owned(),
        message: REFUSED.to_owned(),
    }));
    fake.push_cancel_query(Err(NfseTransportError::Timeout));
    request(&fx).await?;
    let refused = current(&fx).await?;

    five_minutes_later(fx.invoice_id).await?;
    fake.push_cancel_query(Ok(QueryCancellationOutcome::NotFound));
    fake.push_cancel(Err(NfseTransportError::Config("missing key".to_owned())));
    let other = "Outro motivo que nunca foi enviado";
    let retry = nfse::request_cancellation(fx.firm.id, fx.invoice_id, "2", other, &fx.admin).await;
    assert!(retry.is_err_and(|error| error.to_string().contains("nada foi transmitido")));

    let doc = current(&fx).await?;
    assert_refusal_is_shown(&doc);
    assert_eq!(doc.rejection_guidance, refused.rejection_guidance);
    assert!(doc.is_stale, "the wait counts from the request that was sent");
    let (code, reason) = db::query!(
        "SELECT cancellation_reason_code, cancellation_reason_encrypted FROM nfse_documents WHERE id = {doc.id}"
    )
    .select_one_as::<(String, Encrypted<String>)>()
    .await?
    .expect("document");
    assert_eq!((code.as_str(), reason.as_str()), ("1", WHY));
    Ok(())
}

fn assert_refusal_is_shown(doc: &NfseDocumentSummary) {
    assert_eq!(doc.status, "cancelando");
    assert_eq!(doc.rejection_code.as_deref(), Some("E9999"));
    assert!(
        doc.rejection_message
            .as_deref()
            .is_some_and(|text| text.contains(REFUSED))
    );
}

#[laravel::test]
async fn a_lookup_does_not_start_the_wait_again(app: Application) -> laravel::Result<()> {
    let (fx, fake, _guard) = production_firm(&app).await?;
    unanswered_cancellation(&fx, &fake).await?;
    for _ in 0..2 {
        let doc = look_up(&fx).await?;
        assert_eq!(doc.rejection_code.as_deref(), Some("CANCELAMENTO_NAO_LOCALIZADO"));
        assert!(doc.is_stale);
    }
    let (doc, outcome) = request(&fx).await?;
    assert_eq!(
        (doc.status.as_str(), outcome),
        ("cancelada", CancellationOutcome::Cancelled)
    );
    Ok(())
}

/// The substitute note is valid: a new one would be the second, and a cancelled invoice would hide it.
#[laravel::test]
async fn a_replaced_note_allows_only_its_substitute(app: Application) -> laravel::Result<()> {
    let (fx, fake, _guard) = production_firm(&app).await?;
    unanswered_cancellation(&fx, &fake).await?;
    let key = "4".repeat(50);
    fake.push_cancel_query(Ok(QueryCancellationOutcome::Replaced {
        event_xml: "<evento><infEvento><e105102/></infEvento></evento>".to_owned(),
        substitute_key: Some(key.clone()),
    }));
    let doc = look_up(&fx).await?;
    assert_eq!((doc.status.as_str(), doc.replaced), ("cancelada", true));
    assert!(doc.rejection_message.as_deref().is_some_and(|text| text.contains(&key)));
    let mirror = db::query!("SELECT nsfe_number IS NULL FROM invoices WHERE id = {fx.invoice_id}")
        .scalar::<bool>()
        .await?;
    assert_eq!(mirror, Some(true));

    let preview = nfse::preview_for_invoice(fx.firm.id, fx.invoice_id).await?;
    assert!(
        preview
            .blocking_issues
            .iter()
            .any(|issue| issue.contains("nota substituta"))
    );
    let (firm_id, invoice_id, admin_id) = (fx.firm.id, fx.invoice_id, fx.admin.id);
    let blocked = invoicing::cancel(firm_id, invoice_id, "Fatura em duplicidade", admin_id).await;
    assert!(blocked.is_err());
    invoicing::update_nsfe(firm_id, invoice_id, Some("SUBST-1"), Some("2026-12-22"), None, admin_id).await?;
    invoicing::cancel(firm_id, invoice_id, "Fatura em duplicidade", admin_id).await
}
