//! Lookups that settle, or do not settle, what happened to a request, and notes whose date cannot be read
//! (#459).

use app::services::nfse::{
    self, AttemptRef, EmitDpsOutcome, FakeNfseProvider, NfseDocumentSummary, NfseEnvironment, NfseTransportError,
    QueryDpsOutcome, install_test_provider_for_firm,
};
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::json;
use std::sync::Arc;

use super::exits::{REASON, current, five_minutes_later, issue, look_up, post, production_firm};
use super::fixtures::{SERVICE_CENTS, national_fixture};
use super::lifecycle_and_http::{NfseFixture, TAKER_CNPJ, TEST_CNPJ, seeded_firm_and_admin};
use super::recheck_high::create_non_admin_member;

pub(super) fn unclear() -> NfseTransportError {
    NfseTransportError::UnclearReply {
        code: "9001".to_owned(),
        message: "Resposta desconhecida".to_owned(),
        number: None,
    }
}

pub(super) fn note(dps_id: &str, amount: i64, issued: Option<&str>) -> nfse::AuthorizedNote {
    let environment = NfseEnvironment::Producao;
    FakeNfseProvider::sample_authorized_with_dh_proc(
        environment,
        dps_id,
        "20265555",
        TEST_CNPJ,
        TAKER_CNPJ,
        amount,
        issued,
    )
}

#[laravel::test]
async fn a_note_that_was_not_found_is_found_by_a_later_lookup(app: Application) -> laravel::Result<()> {
    let (fx, fake, _guard) = production_firm(&app).await?;
    fake.push_emit(Err(NfseTransportError::Timeout));
    issue(&fx, &fake).await?;
    let doc = look_up(&fx).await?;
    assert_eq!(doc.status, "nao_localizada");
    let found = note(&doc.dps_id, SERVICE_CENTS, Some("2026-12-22T10:00:00-03:00"));
    fake.push_query(Ok(QueryDpsOutcome::Found(found)));
    let body = json!({ "document_id": doc.id });
    post(&app, &fx, &fx.admin, "consulta", body).await.assert_redirect();
    let settled = current(&fx).await?;
    assert_eq!(
        (settled.status.as_str(), settled.invoice_out_of_sync),
        ("autorizada", false)
    );
    assert_eq!(fake.recorded_emits().len(), 1);
    Ok(())
}

#[laravel::test]
async fn a_later_unclear_answer_takes_the_way_out_back(app: Application) -> laravel::Result<()> {
    let (fx, fake, _guard) = production_firm(&app).await?;
    fake.push_emit(Err(NfseTransportError::Timeout));
    issue(&fx, &fake).await?;
    five_minutes_later(fx.invoice_id).await?;
    for reply in [unclear(), NfseTransportError::Timeout] {
        assert!(look_up(&fx).await?.not_found_confirmed);
        fake.push_query(Err(reply));
        let doc = look_up(&fx).await?;
        assert_eq!((doc.status.as_str(), doc.not_found_confirmed), ("incerta", false));
        assert_eq!(
            doc.rejection_guidance, None,
            "the advice for a missing note no longer holds"
        );
    }
    Ok(())
}

/// The stored XML may be unreadable, so the note is fetched again; not finding it explains nothing.
#[laravel::test]
async fn a_conflict_can_be_looked_up_again(app: Application) -> laravel::Result<()> {
    let (fx, fake, _guard) = production_firm(&app).await?;
    fake.push_emit(Err(NfseTransportError::Timeout));
    let sent = issue(&fx, &fake).await?;
    let mut broken = note(&sent.dps_id, SERVICE_CENTS, None);
    broken.xml = "<NFSe><broken".to_owned();
    fake.push_query(Ok(QueryDpsOutcome::Found(broken)));
    let conflict = look_up(&fx).await?;
    assert_eq!(conflict.rejection_code.as_deref(), Some("CONFLITO_NOTA"));
    let still = look_up(&fx).await?;
    assert_eq!(
        (still.status.as_str(), still.rejection_code.as_deref()),
        ("incerta", Some("CONFLITO_NOTA"))
    );
    let readable = note(&sent.dps_id, SERVICE_CENTS, Some("2026-12-22T10:00:00-03:00"));
    fake.push_query(Ok(QueryDpsOutcome::Found(readable)));
    assert_eq!(look_up(&fx).await?.status, "autorizada");
    Ok(())
}

/// The provider looks first, as São Paulo does, and gets no clear answer.
pub(super) fn stopped_before_sending() -> Result<EmitDpsOutcome, NfseTransportError> {
    Err(NfseTransportError::NotSent(Box::new(unclear())))
}

#[laravel::test]
async fn an_attempt_that_never_left_says_so_and_is_closed_with_a_reason(app: Application) -> laravel::Result<()> {
    let (fx, fake, _guard) = production_firm(&app).await?;
    fake.push_emit(stopped_before_sending());
    let doc = issue(&fx, &fake).await?;
    assert_nothing_sent(&doc);
    fake.push_query(Err(unclear()));
    assert_nothing_sent(&look_up(&fx).await?);

    let body = json!({ "document_id": doc.id, "reason_text": REASON });
    let colleague = create_non_admin_member(fx.firm.id).await?;
    post(&app, &fx, &colleague, "encerramento", body.clone())
        .await
        .assert_status(403);
    post(&app, &fx, &fx.admin, "encerramento", body).await.assert_redirect();
    assert_eq!(current(&fx).await?.status, "descartada");
    let next = issue(&fx, &fake).await?;
    assert_eq!(next.status, "autorizada");
    assert_ne!(next.dps_id, doc.dps_id);
    Ok(())
}

fn assert_nothing_sent(doc: &NfseDocumentSummary) {
    assert_eq!((doc.status.as_str(), doc.nothing_sent), ("incerta", true));
    let guidance = doc.rejection_guidance.as_deref().unwrap_or_default();
    assert!(
        guidance.starts_with("Nada foi enviado à autoridade fiscal"),
        "{guidance}"
    );
}

/// The first request left, so a resend that stops early changes nothing about it.
#[laravel::test]
async fn a_resend_that_stops_early_is_not_an_attempt_that_never_left(app: Application) -> laravel::Result<()> {
    let (fx, fake, _guard) = production_firm(&app).await?;
    fake.push_emit(Err(NfseTransportError::Timeout));
    issue(&fx, &fake).await?;
    five_minutes_later(fx.invoice_id).await?;
    look_up(&fx).await?;
    fake.push_emit(stopped_before_sending());
    let doc = issue(&fx, &fake).await?;
    assert_eq!((doc.status.as_str(), doc.nothing_sent), ("incerta", false));
    let guidance = doc.rejection_guidance.as_deref().unwrap_or_default();
    assert!(guidance.contains("O resultado do envio anterior continua desconhecido"));
    let body = json!({ "document_id": doc.id, "reason_text": REASON, "confirm_no_note": true });
    post(&app, &fx, &fx.admin, "encerramento", body)
        .await
        .assert_invalid(&["nfse"]);
    Ok(())
}

/// `ontem` stands for any unreadable `dhProc`.
#[laravel::test]
async fn an_unreadable_processing_date_falls_back_to_the_emission_date(app: Application) -> laravel::Result<()> {
    let (fx, fake, _guard) = production_firm(&app).await?;
    fake.push_emit(Err(NfseTransportError::Timeout));
    let sent = issue(&fx, &fake).await?;
    let mut found = note(&sent.dps_id, SERVICE_CENTS, Some("ontem"));
    let emission = "<dhEmi>2026-12-21T23:30:00-04:00</dhEmi><tpAmb>";
    found.xml = found.xml.replacen("<tpAmb>", emission, 1);
    fake.push_query(Ok(QueryDpsOutcome::Found(found)));
    let doc = look_up(&fx).await?;
    assert_eq!((doc.status.as_str(), doc.invoice_out_of_sync), ("autorizada", false));
    assert_eq!(recorded_date(&fx).await?.as_deref(), Some("2026-12-21"));
    Ok(())
}

async fn recorded_date(fx: &NfseFixture) -> laravel::Result<Option<String>> {
    Ok(
        db::query!("SELECT nsfe_issued_on::text FROM invoices WHERE id = {fx.invoice_id}")
            .scalar::<Option<String>>()
            .await?
            .flatten(),
    )
}

/// Days from today in the database's own calendar for São Paulo, which also dates the document.
async fn day(offset: i32) -> laravel::Result<String> {
    Ok(
        db::query!("SELECT ((NOW() AT TIME ZONE 'America/Sao_Paulo')::date + {offset}::int)::text")
            .scalar::<String>()
            .await?
            .expect("date"),
    )
}

async fn note_without_date(fx: &NfseFixture, fake: &FakeNfseProvider) -> laravel::Result<NfseDocumentSummary> {
    fake.push_emit(Err(NfseTransportError::Timeout));
    let sent = issue(fx, fake).await?;
    fake.push_query(Ok(QueryDpsOutcome::Found(note(&sent.dps_id, SERVICE_CENTS, None))));
    look_up(fx).await
}

#[laravel::test]
async fn an_administrator_types_the_date_that_the_xml_does_not_have(app: Application) -> laravel::Result<()> {
    let (fx, fake, _guard) = production_firm(&app).await?;
    let doc = note_without_date(&fx, &fake).await?;
    assert_eq!(doc.rejection_code.as_deref(), Some("DATA_EMISSAO_AUSENTE"));
    // The document is dated by the database, which follows the real clock.
    app.travel_back();
    let today = day(0).await?;
    let with = |date: &str| json!({ "document_id": doc.id, "issued_on": date });
    let (_, stranger) = seeded_firm_and_admin().await?;
    let colleague = create_non_admin_member(fx.firm.id).await?;
    for (user, status) in [(&stranger, 404), (&colleague, 403)] {
        post(&app, &fx, user, "data-emissao", with(&today))
            .await
            .assert_status(status);
    }
    for wrong in ["", "31/12/2026", "2026-02-30", &day(1).await?, &day(-2).await?] {
        post(&app, &fx, &fx.admin, "data-emissao", with(wrong))
            .await
            .assert_status(422);
    }
    let earliest = day(-1).await?.split('-').rev().collect::<Vec<_>>().join("/");
    let range = format!("Informe uma data entre {earliest} e hoje. Confira a data no portal.");
    post(&app, &fx, &fx.admin, "data-emissao", with(&day(-2).await?))
        .await
        .assert_json_path("errors.issued_on.0", range);
    assert_eq!(recorded_date(&fx).await?, None);

    post(&app, &fx, &fx.admin, "data-emissao", with(&today))
        .await
        .assert_redirect();
    assert_eq!(recorded_date(&fx).await?, Some(today.clone()));
    let settled = current(&fx).await?;
    assert_eq!((settled.invoice_out_of_sync, settled.rejection_code), (false, None));
    post(&app, &fx, &fx.admin, "data-emissao", with(&today))
        .await
        .assert_invalid(&["issued_on"]);
    Ok(())
}

#[laravel::test]
async fn a_typed_date_never_replaces_the_one_in_the_xml(app: Application) -> laravel::Result<()> {
    let (fx, fake, _guard) = production_firm(&app).await?;
    let doc = note_without_date(&fx, &fake).await?;
    app.travel_back();
    let (today, yesterday) = (day(0).await?, day(-1).await?);
    let dated = note(&doc.dps_id, SERVICE_CENTS, Some(&format!("{yesterday}T10:00:00-03:00")));
    let stored = laravel::crypt::encrypt_string(&dated.xml)?;
    db::query!("UPDATE nfse_documents SET authorized_xml_encrypted = {stored} WHERE id = {doc.id}")
        .update()
        .await?;
    let attempt = AttemptRef {
        firm_id: fx.firm.id,
        invoice_id: fx.invoice_id,
        document_id: doc.id,
    };
    let refused = nfse::record_issue_date(&fx.firm, attempt, &today, &fx.admin).await;
    assert!(refused.is_err());
    assert_eq!(recorded_date(&fx).await?, None);
    nfse::record_issue_date(&fx.firm, attempt, &yesterday, &fx.admin).await?;
    assert_eq!(recorded_date(&fx).await?, Some(yesterday));
    Ok(())
}

/// A test mode that only validates keeps nothing, so "not found" would say something that did not happen.
#[laravel::test]
async fn a_lookup_in_a_test_mode_without_notes_says_what_it_is(app: Application) -> laravel::Result<()> {
    let fx = national_fixture(&app).await?;
    let fake = FakeNfseProvider::validate_only("sefin_nacional");
    let _guard = install_test_provider_for_firm(fx.firm.id, Arc::new(fake.clone()));
    fake.push_emit(Err(NfseTransportError::Timeout));
    issue(&fx, &fake).await?;
    let doc = look_up(&fx).await?;
    assert_eq!(doc.rejection_code.as_deref(), Some("TESTE_SEM_REGISTRO"));
    Ok(())
}
