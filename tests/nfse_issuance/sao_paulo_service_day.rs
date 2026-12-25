//! The day of the service on a São Paulo note, and the term to issue it (Decreto municipal 53.151/2012, arts. 90, 92
//! and 134; #459, ADR 0086).

use app::services::nfse::{self, NfsePreview, NoteAnswers, PreviewConfirmation};
use laravel::testing::prelude::*;
use serde_json::{Value, json};

use super::fixtures::{COMPETENCE, confirm_from_preview, set_iss, start_rules_on, travel};
use super::lifecycle_and_http::NfseFixture;
use super::recheck_high::emit_company_invoice_for_iss_test;
use super::sao_paulo_city::{
    MockCity, Note, Reply, SEND, city_client, found, lot_accepted, lot_reply, not_found, test_certificate,
};
use super::sao_paulo_flow::{city_firm, client_of};

async fn on_day(fx: &NfseFixture, day: &str) -> laravel::Result<NfsePreview> {
    let answers = NoteAnswers {
        service_date: Some(day.to_owned()),
        ..NoteAnswers::default()
    };
    nfse::preview_with_answers(fx.firm.id, fx.invoice_id, &answers).await
}

async fn preview(fx: &NfseFixture) -> laravel::Result<NfsePreview> {
    nfse::preview_for_invoice(fx.firm.id, fx.invoice_id).await
}

async fn without_withheld_iss(fx: &mut NfseFixture) -> laravel::Result<()> {
    set_iss(fx.firm.id, Some(500), false).await?;
    fx.invoice_id = emit_company_invoice_for_iss_test(fx.firm.id, fx.admin.id, COMPETENCE).await?;
    let client_id = client_of(fx).await?;
    nfse::save_client_details(fx.firm.id, client_id, fx.admin.id, city_client()).await?;
    Ok(())
}

fn rps_day(shown: &NfsePreview) -> &str {
    let line = shown
        .provider_lines
        .iter()
        .find(|line| line.label == "Data do RPS e do serviço");
    &line.expect("date line").value
}

/// The rate and the reduction are those of today, which matters only for a month that is over.
fn warns_about_settings(shown: &NfsePreview) -> bool {
    let mut lines = shown.provider_lines.iter();
    lines.any(|line| line.label == "Mês já encerrado" && line.value.contains("configurações de hoje"))
}

#[laravel::test]
async fn the_day_stays_today_unless_a_person_types_an_earlier_one_of_the_month(
    app: Application,
) -> laravel::Result<()> {
    let fx = city_firm(&app, "homologacao").await?;
    let shown = preview(&fx).await?;
    let question = shown.note_questions.service_date.clone().expect("question");
    assert_eq!(
        (question.first.as_str(), question.last.as_str()),
        ("2027-03-01", "2027-03-05")
    );
    assert!(!question.required && shown.can_issue);
    assert_eq!(rps_day(&shown), "05/03/2027");
    assert!(!warns_about_settings(&shown));
    assert_eq!(rps_day(&on_day(&fx, "2027-03-02").await?), "02/03/2027");
    for wrong in [
        "2027-02-28",
        "2027-03-06",
        "2027-04-01",
        "20270302",
        "2027-03-02T10:00",
        "ontem",
    ] {
        let issues = on_day(&fx, wrong).await?.blocking_issues;
        assert_eq!(issues.len(), 1, "{wrong}: {issues:?}");
        assert!(
            issues[0].contains("entre 01/03/2027 e 05/03/2027"),
            "{wrong}: {issues:?}"
        );
    }
    // The month of the invoice has not started.
    start_rules_on(&app, "2027-01-01").await;
    travel(&app, "2027-02-20T15:00:00Z")?;
    let early = preview(&fx).await?;
    assert!(early.blocking_issues.join("\n").contains("ainda não começou"));
    assert_eq!(early.note_questions.service_date, None);
    Ok(())
}

/// What the screen posts.
fn emission_body(confirm: &PreviewConfirmation) -> Value {
    json!({
        "environment": confirm.environment, "settings_revision": confirm.settings_revision,
        "service_gross_cents": confirm.service_gross_cents.to_string(),
        "iss_cents": confirm.iss_cents.to_string(), "irrf_cents": confirm.irrf_cents.to_string(),
        "csll_cents": confirm.csll_cents.to_string(), "csrf_cents": confirm.csrf_cents.to_string(),
        "taker_digest": confirm.taker_digest, "service_date": confirm.answers.service_date
    })
}

#[laravel::test]
async fn a_past_month_is_sent_with_the_real_day_and_never_a_proposed_one(app: Application) -> laravel::Result<()> {
    let mut fx = city_firm(&app, "homologacao").await?;
    without_withheld_iss(&mut fx).await?;
    travel(&app, "2027-04-01T15:00:00Z")?;
    let shown = preview(&fx).await?;
    let question = shown.note_questions.service_date.clone().expect("question");
    assert_eq!((question.last.as_str(), question.required), ("2027-03-31", true));
    assert_eq!(rps_day(&shown), "Falta informar o dia do serviço");
    assert!(warns_about_settings(&shown));
    assert!(!shown.can_issue && shown.answers.service_date.is_none());

    let lot = lot_sent_by_the_screen(&app, &fx, "2027-03-29").await?;
    for part in [
        "<dtInicio>2027-03-28</dtInicio><dtFim>2027-03-29</dtFim>",
        "<DataEmissao>2027-03-29</DataEmissao>",
    ] {
        assert!(lot.contains(part), "{part}\n{lot}");
    }
    Ok(())
}

/// The screen sends the day in the address of the preview and again with the confirmation.
async fn lot_sent_by_the_screen(app: &Application, fx: &NfseFixture, day: &str) -> laravel::Result<String> {
    let path = format!("/erp/financeiro/faturamento/{}/nfse", fx.invoice_id);
    app.get(format!("{path}/previa?service_date={day}&fixed_iss_form="))
        .acting_as(&fx.admin)
        .await
        .assert_ok()
        .assert_json_path("answers.service_date", day);
    let (pfx, _) = test_certificate().await;
    let city = MockCity::start(&pfx, vec![lot_reply(true, "")]).await;
    let _guard = nfse::install_test_provider_for_firm(fx.firm.id, std::sync::Arc::new(city.unreleased()));
    let confirm = confirm_from_preview(&on_day(fx, day).await?);
    app.post(format!("{path}/emissao"))
        .acting_as(&fx.admin)
        .json(emission_body(&confirm))
        .await
        .assert_redirect();
    Ok(city.calls().remove(0).message)
}

/// The 10th day after the RPS is still in time. With ISS withheld the term also ends on the 5th of the next month.
#[laravel::test]
async fn a_late_note_warns_with_the_last_day_of_the_term(app: Application) -> laravel::Result<()> {
    let mut fx = city_firm(&app, "homologacao").await?;
    let late = async |fx: &NfseFixture, now: &str, day: &str| -> laravel::Result<Option<String>> {
        travel(&app, &format!("{now}T15:00:00Z"))?;
        let shown = on_day(fx, day).await?;
        assert_eq!(shown.blocking_issues, Vec::<String>::new(), "{now} {day}");
        Ok(shown.note_questions.late_notice)
    };
    assert_eq!(late(&fx, "2027-04-05", "2027-03-28").await?, None);
    let withheld = late(&fx, "2027-04-06", "2027-03-28").await?.expect("notice");
    assert!(withheld.contains("terminou em 05/04/2027"), "{withheld}");

    without_withheld_iss(&mut fx).await?;
    assert_eq!(late(&fx, "2027-04-07", "2027-03-28").await?, None);
    assert_eq!(late(&fx, "2027-03-15", "2027-03-05").await?, None);
    let same_month = late(&fx, "2027-03-16", "2027-03-05").await?.expect("notice");
    for part in [
        "terminou em 15/03/2027",
        "art. 92",
        "multa de 20% do ISS",
        "Ainda não sabemos se o envio eletrônico",
        "só um teste",
    ] {
        assert!(same_month.contains(part), "{part}: {same_month}");
    }
    Ok(())
}

#[laravel::test]
async fn a_late_note_needs_a_person_who_saw_the_notice(app: Application) -> laravel::Result<()> {
    let mut fx = city_firm(&app, "homologacao").await?;
    without_withheld_iss(&mut fx).await?;
    travel(&app, "2027-03-16T15:00:00Z")?;
    let shown = on_day(&fx, "2027-03-05").await?;
    let mut confirm = confirm_from_preview(&shown);
    confirm.late_notice_seen = false;
    let (pfx, _) = test_certificate().await;
    let city = MockCity::start(&pfx, vec![lot_reply(true, "")]).await;
    let provider = city.unreleased();
    let unseen = nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm, &provider).await;
    assert!(unseen.is_err() && city.calls().is_empty());
    confirm.late_notice_seen = true;
    let doc = nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm, &provider).await?;
    assert_eq!(doc.status, "validada_teste");
    Ok(())
}

/// The first lot is lost, and the city answers the second one with a note of that day.
fn lost_then_issued(day: &'static str) -> Vec<Reply> {
    let note = Note {
        rps_date: day,
        ..Note::default()
    };
    vec![
        not_found(),
        Reply::Http(503),
        not_found(),
        not_found(),
        lot_accepted(1, 321),
        found(&[note]),
    ]
}

/// The day is part of the signed request, so a resend in the next month asks nothing and changes nothing.
#[laravel::test]
async fn a_resend_keeps_the_typed_day(app: Application) -> laravel::Result<()> {
    let mut fx = city_firm(&app, "producao").await?;
    without_withheld_iss(&mut fx).await?;
    let (pfx, _) = test_certificate().await;
    let city = MockCity::start(&pfx, lost_then_issued("2027-03-02")).await;
    let provider = city.released();
    let _guard = nfse::install_test_provider_for_firm(fx.firm.id, std::sync::Arc::new(provider.clone()));
    let confirm = confirm_from_preview(&on_day(&fx, "2027-03-02").await?);
    nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm, &provider).await?;
    nfse::reconcile_uncertain(fx.firm.id, fx.invoice_id, &fx.admin).await?;

    travel(&app, "2027-04-02T15:00:00Z")?;
    let shown = preview(&fx).await?;
    assert!(shown.is_same_id_resend && shown.can_issue);
    assert_eq!(shown.note_questions, nfse::NoteQuestions::default());
    let doc = nfse::issue_for_invoice(
        fx.firm.id,
        fx.invoice_id,
        &fx.admin,
        &confirm_from_preview(&shown),
        &provider,
    )
    .await?;
    assert_eq!(doc.status, "autorizada");
    let sent = city.calls().into_iter().filter(|call| call.action == SEND);
    let lots: Vec<String> = sent.map(|call| call.message).collect();
    assert_eq!((lots.len(), &lots[0]), (2, &lots[1]));
    assert!(lots[0].contains("<DataEmissao>2027-03-02</DataEmissao>"));
    Ok(())
}
