//! Evidence that outlasts later answers: a note the authority showed but ActaZ could not fetch, a resend that
//! was refused, and a closed production attempt beside an open test note (#459, ADR 0086 §5).

use app::services::invoicing;
use app::services::nfse::{self, EmitDpsOutcome, FakeNfseProvider, NfseTransportError, QueryDpsOutcome};
use laravel::testing::prelude::*;
use serde_json::json;

use super::exits::{
    REASON, current, finance_colleague, five_minutes_later, issue, issue_is_refused, logged, look_up, post,
    production_firm, sent_and_not_found,
};
use super::exits_lookup::{note, unclear};
use super::fixtures::{SERVICE_CENTS, national_settings};
use super::lifecycle_and_http::NfseFixture;

const SEEN: &str = "A autoridade fiscal localizou uma nota ilegível.";

/// The authority named a note that ActaZ could not read.
pub(super) fn seen(number: Option<&str>) -> NfseTransportError {
    NfseTransportError::UnclearReply {
        code: "NOTA_LOCALIZADA".to_owned(),
        message: SEEN.to_owned(),
        number: number.map(str::to_owned),
    }
}

fn refusal(code: &str) -> EmitDpsOutcome {
    EmitDpsOutcome::Rejected {
        code: code.to_owned(),
        message: "Motivo da recusa".to_owned(),
    }
}

/// Nothing may be closed, sent or cancelled while a note may be valid.
async fn assert_blocked(app: &Application, fx: &NfseFixture, fake: &FakeNfseProvider) -> laravel::Result<()> {
    let doc = current(fx).await?;
    let body = json!({ "document_id": doc.id, "reason_text": REASON, "confirm_no_note": true });
    post(app, fx, &fx.admin, "encerramento", body)
        .await
        .assert_invalid(&["nfse"]);
    issue_is_refused(fx, fake, "NFS-e incerta").await?;
    let cancelled = invoicing::cancel(fx.firm.id, fx.invoice_id, "Fatura em duplicidade", fx.admin.id).await;
    assert!(cancelled.is_err());
    Ok(())
}

#[laravel::test]
async fn no_later_answer_takes_back_a_note_that_was_seen(app: Application) -> laravel::Result<()> {
    let (fx, fake, _guard) = production_firm(&app).await?;
    fake.push_emit(Err(seen(Some("321"))));
    let doc = issue(&fx, &fake).await?;
    five_minutes_later(fx.invoice_id).await?;
    for later in [
        Ok(QueryDpsOutcome::NotFound),
        Err(NfseTransportError::Timeout),
        Err(unclear()),
        Err(seen(None)),
    ] {
        fake.push_query(later);
        let doc = look_up(&fx).await?;
        assert_eq!((doc.status.as_str(), doc.not_found_confirmed), ("incerta", false));
        assert_eq!(doc.rejection_code.as_deref(), Some("NOTA_LOCALIZADA"));
        assert_eq!(doc.nfse_number.as_deref(), Some("321"));
        assert_eq!(doc.rejection_message.as_deref(), Some(SEEN));
        assert_blocked(&app, &fx, &fake).await?;
    }
    fake.push_query(Ok(QueryDpsOutcome::Found(note(
        &doc.dps_id,
        SERVICE_CENTS,
        Some("2026-12-22T10:00:00-03:00"),
    ))));
    let settled = look_up(&fx).await?;
    assert_eq!((settled.status.as_str(), settled.rejection_code), ("autorizada", None));
    Ok(())
}

/// "This document already exists" is a note without a number, also for the first sending.
#[laravel::test]
async fn a_duplicate_answer_counts_as_a_note_that_was_seen(app: Application) -> laravel::Result<()> {
    let (fx, fake, _guard) = production_firm(&app).await?;
    fake.push_emit(Ok(refusal("E0014")));
    let doc = issue(&fx, &fake).await?;
    assert_eq!(doc.rejection_code.as_deref(), Some("NOTA_LOCALIZADA"));
    assert_eq!(doc.nfse_number, None);
    five_minutes_later(fx.invoice_id).await?;
    assert_eq!(look_up(&fx).await?.status, "incerta");
    assert_blocked(&app, &fx, &fake).await?;
    fake.push_query(Err(seen(Some("322"))));
    assert_eq!(look_up(&fx).await?.nfse_number.as_deref(), Some("322"));
    Ok(())
}

async fn register(fx: &NfseFixture, user_id: i64, number: &str) -> laravel::Result<bool> {
    let date = Some("2026-12-22");
    invoicing::update_nsfe(fx.firm.id, fx.invoice_id, Some(number), date, None, user_id).await
}

#[laravel::test]
async fn an_administrator_registers_a_note_that_was_seen(app: Application) -> laravel::Result<()> {
    let (fx, fake, _guard) = production_firm(&app).await?;
    fake.push_emit(Err(seen(Some("321"))));
    let doc = issue(&fx, &fake).await?;
    let colleague = finance_colleague(fx.firm.id).await?;
    assert!(register(&fx, colleague.id, "321").await.is_err());
    assert!(register(&fx, fx.admin.id, "999").await.is_err());
    assert_eq!(current(&fx).await?.status, "incerta");

    assert!(register(&fx, fx.admin.id, "00321").await?);
    assert_eq!(current(&fx).await?.status, "encerrada_nota_manual");
    let entries = logged(doc.id, "finance.nfse.registered_by_hand").await?;
    assert_eq!(
        entries,
        [json!({ "invoice_id": fx.invoice_id, "nfse_document_id": doc.id })]
    );
    issue_is_refused(&fx, &fake, "já foi registrada por um administrador").await?;
    invoicing::cancel(fx.firm.id, fx.invoice_id, "Fatura em duplicidade", fx.admin.id).await?;
    Ok(())
}

/// Without a number from the authority the administrator reads it on the portal. Any other open attempt still
/// excludes the manual record.
#[laravel::test]
async fn only_a_note_that_was_seen_is_registered_beside_an_attempt(app: Application) -> laravel::Result<()> {
    let (fx, fake, _guard) = production_firm(&app).await?;
    fake.push_emit(Err(NfseTransportError::Timeout));
    issue(&fx, &fake).await?;
    assert!(register(&fx, fx.admin.id, "555").await.is_err());
    look_up(&fx).await?;
    assert!(register(&fx, fx.admin.id, "555").await.is_err());
    fake.push_query(Err(seen(None)));
    look_up(&fx).await?;
    assert!(register(&fx, fx.admin.id, "555").await?);
    let ended = current(&fx).await?;
    assert_eq!(
        (ended.status.as_str(), ended.nfse_number.as_deref()),
        ("encerrada_nota_manual", Some("555"))
    );
    Ok(())
}

/// The first request keeps its unknown result, and the page keeps saying why a resend does not help.
#[laravel::test]
async fn a_refused_resend_settles_nothing_and_keeps_its_reason(app: Application) -> laravel::Result<()> {
    let (fx, fake, _guard) = production_firm(&app).await?;
    let first = sent_and_not_found(&fx, &fake).await?;
    fake.push_emit(Ok(refusal("E0999")));
    let doc = issue(&fx, &fake).await?;
    assert_eq!((doc.id, doc.status.as_str()), (first.id, "incerta"));
    let reason = doc.rejection_message.clone().expect("reason");
    assert!(reason.contains("recusou o reenvio (E0999)"), "{reason}");
    assert_blocked(&app, &fx, &fake).await?;

    five_minutes_later(fx.invoice_id).await?;
    for (reply, status) in [
        (Err(NfseTransportError::Timeout), "incerta"),
        (Err(unclear()), "incerta"),
        (Ok(QueryDpsOutcome::NotFound), "nao_localizada"),
        (Err(unclear()), "incerta"),
        (Ok(QueryDpsOutcome::NotFound), "nao_localizada"),
    ] {
        fake.push_query(reply);
        let doc = look_up(&fx).await?;
        assert_eq!(doc.status, status);
        assert_eq!(doc.rejection_code.as_deref(), Some("REENVIO_RECUSADO"));
        assert_eq!(doc.rejection_message.as_deref(), Some(reason.as_str()));
    }
    let body = json!({ "document_id": first.id, "reason_text": REASON, "confirm_no_note": true });
    post(&app, &fx, &fx.admin, "encerramento", body).await.assert_redirect();
    assert_eq!(current(&fx).await?.status, "encerrada_sem_nota");
    Ok(())
}

/// Only the refusal of a first request settles the attempt, because nothing else had left.
#[laravel::test]
async fn a_refused_first_request_gets_a_new_number_next_time(app: Application) -> laravel::Result<()> {
    let (fx, fake, _guard) = production_firm(&app).await?;
    fake.push_emit(Ok(refusal("E0999")));
    let refused = issue(&fx, &fake).await?;
    assert_eq!(
        (refused.status.as_str(), refused.rejection_code.as_deref()),
        ("rejeitada", Some("E0999"))
    );
    let next = issue(&fx, &fake).await?;
    assert_eq!(next.status, "autorizada");
    assert_ne!(next.dps_id, refused.dps_id);
    Ok(())
}

/// Otherwise the page would hide the warning before the invoice is cancelled.
#[laravel::test]
async fn a_closed_production_attempt_is_shown_beside_an_open_test_note(app: Application) -> laravel::Result<()> {
    let (fx, fake, _guard) = production_firm(&app).await?;
    let closed = sent_and_not_found(&fx, &fake).await?;
    let body = json!({ "document_id": closed.id, "reason_text": REASON, "confirm_no_note": true });
    post(&app, &fx, &fx.admin, "encerramento", body).await.assert_redirect();
    nfse::save_settings(&fx.firm, &fx.admin, national_settings()).await?;
    fake.push_emit(Err(NfseTransportError::Timeout));
    let test = issue(&fx, &fake).await?;
    assert_eq!(
        (test.environment.as_str(), test.status.as_str()),
        ("homologacao", "incerta")
    );
    let shown = current(&fx).await?;
    assert_eq!((shown.id, shown.status.as_str()), (closed.id, "encerrada_sem_nota"));
    let tests = nfse::latest_test_documents_by_invoice(fx.firm.id).await?;
    assert_eq!(tests[&fx.invoice_id].id, test.id);
    Ok(())
}

#[laravel::test]
async fn an_empty_reason_is_explained_in_portuguese(app: Application) -> laravel::Result<()> {
    let (fx, _fake, _guard) = production_firm(&app).await?;
    let cancel = json!({ "reason_code": "1", "reason_text": "" });
    let conflict = json!({ "reason_text": "", "confirm_not_ours": true });
    for (action, body, text) in [
        (
            "cancelamento",
            cancel,
            "A justificativa do cancelamento deve ter entre 15 e 255 caracteres.",
        ),
        (
            "conflito",
            conflict,
            "Informe uma justificativa entre 15 e 255 caracteres.",
        ),
    ] {
        post(&app, &fx, &fx.admin, action, body)
            .await
            .assert_status(422)
            .assert_json_path("errors.reason_text.0", text);
    }
    Ok(())
}
