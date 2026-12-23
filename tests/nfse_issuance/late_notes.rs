//! Notes that come back after somebody closed their attempt: the answer to a lookup or to a sending that was
//! still on its way. They are stored and the attempt is opened again, never only logged (#459, ADR 0086 §5).

use std::time::Duration;

use app::services::invoicing;
use app::services::nfse::{
    self, AttemptRef, EmitDpsOutcome, FakeNfseProvider, NfseDocumentSummary, NfseTransportError, QueryDpsOutcome,
};
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::json;

use super::exits::{
    REASON, current, five_minutes_later, issue, issue_is_refused, logged, look_up, post, production_firm,
    sent_and_not_found,
};
use super::exits_lookup::{note, stopped_before_sending, unclear};
use super::fixtures::{SERVICE_CENTS, national_fixture};
use super::lifecycle_and_http::{NfseFixture, TAKER_CNPJ, TEST_CNPJ};
use super::notes_seen::seen;

type Lookup = Result<QueryDpsOutcome, NfseTransportError>;

/// Runs `request` and, between its leaving and its answer, `meanwhile`. Nothing waits for a clock.
async fn during<R, T>(
    held: nfse::fake::HeldRequest,
    request: impl Future<Output = R>,
    meanwhile: impl AsyncFnOnce() -> laravel::Result<T>,
) -> laravel::Result<(R, T)> {
    let steps = async {
        held.left().await;
        let done = meanwhile().await;
        held.answer().await;
        done
    };
    let both = async { tokio::join!(request, steps) };
    let (answer, done) = tokio::time::timeout(Duration::from_secs(30), both)
        .await
        .expect("the request left and was answered");
    Ok((answer, done?))
}

/// One lookup that is answered with `reply` after `meanwhile`.
async fn look_up_during(
    fx: &NfseFixture,
    fake: &FakeNfseProvider,
    reply: Lookup,
    meanwhile: impl AsyncFnOnce() -> laravel::Result<()>,
) -> laravel::Result<NfseDocumentSummary> {
    fake.push_query(reply);
    let (found, ()) = during(fake.hold_next_query(), look_up(fx), meanwhile).await?;
    found
}

fn found(dps_id: &str) -> Lookup {
    let issued = Some("2026-12-22T10:00:00-03:00");
    Ok(QueryDpsOutcome::Found(note(dps_id, SERVICE_CENTS, issued)))
}

async fn close(fx: &NfseFixture, document_id: i64) -> laravel::Result<()> {
    let attempt = AttemptRef {
        firm_id: fx.firm.id,
        invoice_id: fx.invoice_id,
        document_id,
    };
    nfse::close_attempt(&fx.firm, attempt, REASON, true, &fx.admin)
        .await
        .map(|_| ())
}

async fn cancel_invoice(fx: &NfseFixture) -> laravel::Result<()> {
    invoicing::cancel(fx.firm.id, fx.invoice_id, "Fatura em duplicidade", fx.admin.id)
        .await
        .map(|_| ())
}

async fn recorded_number(fx: &NfseFixture) -> laravel::Result<Option<String>> {
    Ok(
        db::query!("SELECT nsfe_number FROM invoices WHERE id = {fx.invoice_id}")
            .scalar::<Option<String>>()
            .await?
            .flatten(),
    )
}

/// Status, reason code and number of a document.
fn state(doc: &NfseDocumentSummary) -> (&str, Option<&str>, Option<&str>) {
    (&doc.status, doc.rejection_code.as_deref(), doc.nfse_number.as_deref())
}

const AUTHORIZED: (&str, Option<&str>, Option<&str>) = ("autorizada", None, Some("20265555"));
const CONFLICT: (&str, Option<&str>, Option<&str>) = ("incerta", Some("CONFLITO_NOTA"), Some("20265555"));

/// An earlier "not found" is no reason to close while a new lookup is on its way.
#[laravel::test]
async fn closing_waits_for_a_lookup_that_is_on_its_way(app: Application) -> laravel::Result<()> {
    let (fx, fake, _guard) = production_firm(&app).await?;
    let doc = sent_and_not_found(&fx, &fake).await?;
    assert!(doc.not_found_confirmed);
    let refused = async || {
        assert!(close(&fx, doc.id).await.is_err());
        Ok(())
    };
    let again = look_up_during(&fx, &fake, Ok(QueryDpsOutcome::NotFound), refused).await?;
    assert_eq!(
        (again.status.as_str(), again.not_found_confirmed),
        ("nao_localizada", true)
    );
    let settled = look_up_during(&fx, &fake, found(&doc.dps_id), refused).await?;
    assert_eq!(state(&settled), AUTHORIZED);
    Ok(())
}

#[laravel::test]
async fn a_note_found_after_the_closing_opens_the_attempt_again(app: Application) -> laravel::Result<()> {
    let (fx, fake, _guard) = production_firm(&app).await?;
    fake.push_emit(stopped_before_sending());
    let doc = issue(&fx, &fake).await?;
    let closing = async || {
        let body = json!({ "document_id": doc.id, "reason_text": REASON });
        post(&app, &fx, &fx.admin, "encerramento", body).await.assert_redirect();
        assert_eq!(current(&fx).await?.status, "descartada");
        Ok(())
    };
    let settled = look_up_during(&fx, &fake, found(&doc.dps_id), closing).await?;
    assert_eq!(state(&settled), AUTHORIZED);
    assert_eq!((settled.cancelled_at, settled.nothing_sent), (None, false));
    assert_eq!(recorded_number(&fx).await?.as_deref(), Some("20265555"));
    let entries = logged(doc.id, "finance.nfse.authorized").await?;
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["reopened_from"], "descartada");
    issue_is_refused(&fx, &fake, "NFS-e autorizada").await
}

/// A person decides first; the next lookup then adopts the note, so that it can be cancelled from ActaZ.
#[laravel::test]
async fn a_note_found_after_the_invoice_was_cancelled_is_a_conflict(app: Application) -> laravel::Result<()> {
    let (fx, fake, _guard) = production_firm(&app).await?;
    fake.push_emit(stopped_before_sending());
    let doc = issue(&fx, &fake).await?;
    let closing = async || {
        close(&fx, doc.id).await?;
        cancel_invoice(&fx).await
    };
    let late = look_up_during(&fx, &fake, found(&doc.dps_id), closing).await?;
    assert_eq!(state(&late), CONFLICT);
    let explained = late.rejection_message.as_deref().unwrap_or_default();
    assert!(explained.contains("depois que a fatura foi cancelada"), "{explained}");

    fake.push_query(found(&doc.dps_id));
    assert_eq!(state(&look_up(&fx).await?), AUTHORIZED);
    let reason = "Fatura cancelada antes de a nota aparecer";
    let ended = nfse::cancel_authorized(fx.firm.id, fx.invoice_id, "1", reason, &fx.admin).await?;
    assert_eq!(ended.status, "cancelada");
    Ok(())
}

/// Two notes for one invoice: both stay visible, nothing more is sent, and an administrator closes the late one.
#[laravel::test]
async fn a_note_found_beside_another_one_is_a_conflict(app: Application) -> laravel::Result<()> {
    let (fx, fake, _guard) = production_firm(&app).await?;
    fake.push_emit(stopped_before_sending());
    let doc = issue(&fx, &fake).await?;
    let closing_and_issuing = async || {
        close(&fx, doc.id).await?;
        assert_eq!(issue(&fx, &fake).await?.status, "autorizada");
        Ok(())
    };
    let late = look_up_during(&fx, &fake, found(&doc.dps_id), closing_and_issuing).await?;
    assert_eq!(state(&late), CONFLICT);
    let other = recorded_number(&fx).await?;
    assert_ne!(other.as_deref(), Some("20265555"));
    assert_eq!(current(&fx).await?.id, doc.id, "the page shows the note to explain");
    issue_is_refused(&fx, &fake, "NFS-e incerta").await?;
    assert!(cancel_invoice(&fx).await.is_err());

    // Looking it up again changes nothing: the other note is still there.
    fake.push_query(found(&doc.dps_id));
    assert_eq!(state(&look_up(&fx).await?), CONFLICT);
    let body = json!({ "reason_text": "A nota tardia foi cancelada no portal.", "confirm_not_ours": true });
    post(&app, &fx, &fx.admin, "conflito", body).await.assert_redirect();
    let shown = current(&fx).await?;
    assert_eq!((shown.status.as_str(), shown.nfse_number), ("autorizada", other));
    assert_eq!(fake.recorded_emits().len(), 2);
    Ok(())
}

/// Also when the other attempt ended without a note: ActaZ holds a note that matches this invoice.
#[laravel::test]
async fn a_late_note_that_was_closed_still_forbids_another_one(app: Application) -> laravel::Result<()> {
    let (fx, fake, _guard) = production_firm(&app).await?;
    fake.push_emit(stopped_before_sending());
    let doc = issue(&fx, &fake).await?;
    let closing_and_starting = async || {
        close(&fx, doc.id).await?;
        fake.push_emit(stopped_before_sending());
        assert_eq!(issue(&fx, &fake).await?.status, "incerta");
        Ok(())
    };
    let late = look_up_during(&fx, &fake, found(&doc.dps_id), closing_and_starting).await?;
    assert_eq!(state(&late), CONFLICT);
    issue_is_refused(&fx, &fake, "NFS-e incerta").await?;

    let body = json!({ "reason_text": "Conferido no portal, só existe esta nota.", "confirm_not_ours": true });
    post(&app, &fx, &fx.admin, "conflito", body).await.assert_redirect();
    let other = current(&fx).await?;
    assert_eq!((other.status.as_str(), other.nothing_sent), ("incerta", true));
    close(&fx, other.id).await?;
    let shown = current(&fx).await?;
    assert_eq!((shown.id, shown.status.as_str()), (doc.id, "encerrada_conflito"));
    issue_is_refused(&fx, &fake, "apareceu depois do encerramento").await?;
    register(&fx, "20265555").await?;
    assert_eq!(recorded_number(&fx).await?.as_deref(), Some("20265555"));
    Ok(())
}

async fn register(fx: &NfseFixture, number: &str) -> laravel::Result<()> {
    let date = Some("2026-12-22");
    invoicing::update_nsfe(fx.firm.id, fx.invoice_id, Some(number), date, None, fx.admin.id)
        .await
        .map(|_| ())
}

/// The page asks for both, a new lookup and then the manual record, so they can cross. A person may type zeros
/// in front of the number, which does not make it another note.
#[laravel::test]
async fn the_note_that_was_registered_by_hand_is_the_one_that_comes(app: Application) -> laravel::Result<()> {
    for number in [Some("20265555"), None] {
        let (fx, fake, _guard) = production_firm(&app).await?;
        fake.push_emit(Err(seen(number)));
        let doc = issue(&fx, &fake).await?;
        let registering = async || register(&fx, "0020265555").await;
        let known = look_up_during(&fx, &fake, Err(seen(Some("20265555"))), registering).await?;
        assert_eq!((known.status.as_str(), known.nfse_number.as_deref()), BY_HAND);
        assert_eq!(recorded_number(&fx).await?.as_deref(), Some("20265555"));
        issue_is_refused(&fx, &fake, "já foi registrada por um administrador").await?;
        assert_eq!(current(&fx).await?.id, doc.id);
    }
    Ok(())
}

const BY_HAND: (&str, Option<&str>) = ("encerrada_nota_manual", Some("20265555"));

#[laravel::test]
async fn a_note_registered_by_hand_is_adopted_when_it_comes(app: Application) -> laravel::Result<()> {
    let (fx, fake, _guard) = production_firm(&app).await?;
    fake.push_emit(Err(seen(Some("20265555"))));
    let doc = issue(&fx, &fake).await?;
    let registering = async || register(&fx, "0020265555").await;
    let adopted = look_up_during(&fx, &fake, found(&doc.dps_id), registering).await?;
    assert_eq!(state(&adopted), AUTHORIZED);
    let reason = "Erro de preenchimento identificado na conferencia";
    let ended = nfse::cancel_authorized(fx.firm.id, fx.invoice_id, "1", reason, &fx.admin).await?;
    assert_eq!(ended.status, "cancelada");
    assert_eq!(recorded_number(&fx).await?, None);
    Ok(())
}

/// The same for an attempt that was closed and then registered like any other note.
#[laravel::test]
async fn a_late_note_with_the_registered_number_is_no_second_note(app: Application) -> laravel::Result<()> {
    let (fx, fake, _guard) = production_firm(&app).await?;
    fake.push_emit(stopped_before_sending());
    let doc = issue(&fx, &fake).await?;
    let closing_and_registering = async || {
        close(&fx, doc.id).await?;
        register(&fx, "0020265555").await
    };
    let adopted = look_up_during(&fx, &fake, found(&doc.dps_id), closing_and_registering).await?;
    assert_eq!(state(&adopted), AUTHORIZED);
    Ok(())
}

#[laravel::test]
async fn a_note_only_seen_after_the_closing_opens_the_attempt_again(app: Application) -> laravel::Result<()> {
    let (fx, fake, _guard) = production_firm(&app).await?;
    fake.push_emit(stopped_before_sending());
    let doc = issue(&fx, &fake).await?;
    let closing = async || close(&fx, doc.id).await;
    let late = look_up_during(&fx, &fake, Err(seen(Some("321"))), closing).await?;
    assert_eq!(state(&late), ("incerta", Some("NOTA_LOCALIZADA"), Some("321")));
    assert_eq!((late.cancelled_at, late.nothing_sent), (None, false));
    assert!(close(&fx, doc.id).await.is_err());
    issue_is_refused(&fx, &fake, "NFS-e incerta").await
}

/// An unclear answer brings no note, so it never opens a closed attempt.
#[laravel::test]
async fn an_answer_without_a_note_leaves_a_closed_attempt_closed(app: Application) -> laravel::Result<()> {
    for reply in [
        Ok(QueryDpsOutcome::NotFound),
        Err(unclear()),
        Err(NfseTransportError::Timeout),
    ] {
        let (fx, fake, _guard) = production_firm(&app).await?;
        fake.push_emit(stopped_before_sending());
        let doc = issue(&fx, &fake).await?;
        let closing = async || close(&fx, doc.id).await;
        assert!(look_up_during(&fx, &fake, reply, closing).await.is_err());
        assert_eq!(current(&fx).await?.status, "descartada");
    }
    Ok(())
}

/// A test attempt can be closed at any time, also while a lookup is on its way.
#[laravel::test]
async fn a_test_note_found_after_the_closing_never_touches_the_invoice(app: Application) -> laravel::Result<()> {
    let fx = national_fixture(&app).await?;
    let fake = FakeNfseProvider::new();
    let _guard = nfse::install_test_provider_for_firm(fx.firm.id, std::sync::Arc::new(fake.clone()));
    fake.push_emit(Err(NfseTransportError::Timeout));
    issue(&fx, &fake).await?;
    let doc = look_up(&fx).await?;
    let now = laravel::now().timestamp();
    let test_note =
        FakeNfseProvider::sample_authorized_full(&doc.dps_id, "77", TEST_CNPJ, TAKER_CNPJ, SERVICE_CENTS, now);
    let closing = async || close(&fx, doc.id).await;
    let late = look_up_during(&fx, &fake, Ok(QueryDpsOutcome::Found(test_note)), closing).await?;
    assert_eq!(state(&late), ("autorizada", None, Some("77")));
    assert_eq!(recorded_number(&fx).await?, None);
    Ok(())
}

/// A sending that was given up for lost answers after the attempt was closed.
#[laravel::test]
async fn a_late_answer_to_the_sending_is_never_lost(app: Application) -> laravel::Result<()> {
    let refusal = EmitDpsOutcome::Rejected {
        code: "E0999".to_owned(),
        message: "Recusada".to_owned(),
    };
    for refused in [false, true] {
        let (fx, fake, _guard) = production_firm(&app).await?;
        let held = fake.hold_next_emit();
        if refused {
            fake.push_emit(Ok(refusal.clone()));
        }
        let closing = async || {
            five_minutes_later(fx.invoice_id).await?;
            let doc = look_up(&fx).await?;
            assert!(doc.not_found_confirmed);
            close(&fx, doc.id).await
        };
        let (sent, ()) = during(held, issue(&fx, &fake), closing).await?;
        assert_eq!(sent.is_err(), refused, "a refusal changes nothing any more");
        let shown = current(&fx).await?;
        let expected = if refused { "encerrada_sem_nota" } else { "autorizada" };
        assert_eq!(shown.status, expected);
        assert_eq!(recorded_number(&fx).await?.is_some(), !refused);
    }
    Ok(())
}
