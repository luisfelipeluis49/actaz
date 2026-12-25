//! A partnership with a fixed ISS in São Paulo: how the city's answers to tests decide the rate of the note
//! (#459, ADR 0086).

use app::services::nfse::{
    self, FirmNfseSettings, FixedIssForm, FixedIssLesson, FixedIssRecord, LotAnswer, NfsePreview, NfseProvider,
    SaoPauloNfseProvider, UpdateNfseSettingsInput,
};
use laravel::db;
use laravel::testing::prelude::*;

use super::fixtures::{COMPETENCE, confirm_from_preview, set_iss};
use super::lifecycle_and_http::NfseFixture;
use super::recheck_high::emit_company_invoice_for_iss_test;
use super::routing_and_xsd::assert_valid_xsd;
use super::sao_paulo_city::{
    MockCity, Note, Reply, city_client, found, lot_accepted, lot_alert, lot_refused, lot_reply, not_found,
    test_certificate,
};
use super::sao_paulo_flow::{city_firm, client_of, issue, sao_paulo_city_settings};

const PARTNERSHIP_CODE: &str = "03379";
const PARTNERSHIP_RATE: &str = "ISS fixo";

fn partnership_settings(environment: &str) -> UpdateNfseSettingsInput {
    let mut settings = sao_paulo_city_settings(environment);
    settings.reg_esp_trib = "6".to_owned();
    settings.municipal_service_code = Some(PARTNERSHIP_CODE.to_owned());
    settings
}

/// The firm still says that companies withhold ISS, which must not reach the invoice.
async fn partnership(app: &Application, environment: &str) -> laravel::Result<NfseFixture> {
    let mut fx = city_firm(app, environment).await?;
    db::query!("UPDATE firms SET iss_fixo = TRUE WHERE id = {fx.firm.id}")
        .update()
        .await?;
    set_iss(fx.firm.id, Some(500), true).await?;
    nfse::save_settings(&fx.firm, &fx.admin, partnership_settings(environment)).await?;
    new_invoice(&mut fx).await?;
    Ok(fx)
}

async fn new_invoice(fx: &mut NfseFixture) -> laravel::Result<()> {
    fx.invoice_id = emit_company_invoice_for_iss_test(fx.firm.id, fx.admin.id, COMPETENCE).await?;
    let client_id = client_of(fx).await?;
    nfse::save_client_details(fx.firm.id, client_id, fx.admin.id, city_client()).await?;
    Ok(())
}

async fn preview(fx: &NfseFixture) -> laravel::Result<NfsePreview> {
    nfse::preview_for_invoice(fx.firm.id, fx.invoice_id).await
}

async fn answering(fx: &NfseFixture, form: FixedIssForm) -> laravel::Result<NfsePreview> {
    let answers = nfse::NoteAnswers {
        fixed_iss_form: Some(form),
        ..Default::default()
    };
    nfse::preview_with_answers(fx.firm.id, fx.invoice_id, &answers).await
}

async fn learned(fx: &NfseFixture) -> laravel::Result<FixedIssRecord> {
    Ok(nfse::get_settings(fx.firm.id).await?.fixed_iss)
}

async fn store_form(fx: &NfseFixture, form: &str) -> laravel::Result<()> {
    db::query!(
        "UPDATE firm_nfse_settings SET fixed_iss_form = {form}, fixed_iss_form_accepted_at = NOW(),
            fixed_iss_zero_refused_at = NOW() WHERE firm_id = {fx.firm.id}"
    )
    .update()
    .await?;
    Ok(())
}

fn rate_line(shown: &NfsePreview) -> &str {
    let found = shown.provider_lines.iter().find(|line| line.label == PARTNERSHIP_RATE);
    &found.expect("line of the fixed ISS").value
}

/// Sends the note of `shown` to a city that answers `reply`. Returns the status and code, and the lot.
async fn send(
    fx: &NfseFixture,
    shown: &NfsePreview,
    reply: Reply,
) -> laravel::Result<(String, Option<String>, String)> {
    let (pfx, _) = test_certificate().await;
    let city = MockCity::start(&pfx, vec![reply]).await;
    assert_eq!(shown.blocking_issues, Vec::<String>::new());
    let confirm = confirm_from_preview(shown);
    let doc = nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm, &city.unreleased()).await?;
    let lot = city.calls().remove(0).message;
    if let Ok(dir) = std::env::var("SP_NFSE_SCHEMAS_DIR") {
        assert_valid_xsd(&format!("{dir}/PedidoEnvioLoteRPS_v02.xsd"), &lot);
    }
    Ok((doc.status, doc.rejection_code, lot))
}

#[laravel::test]
async fn an_accepted_test_with_a_zero_rate_is_kept_for_the_firm(app: Application) -> laravel::Result<()> {
    let fx = partnership(&app, "homologacao").await?;
    let shown = preview(&fx).await?;
    assert_eq!(shown.amounts.iss_cents, "0", "a fixed ISS is never withheld");
    assert!(rate_line(&shown).contains("0,00") && rate_line(&shown).contains("ainda não confirmada"));
    assert_eq!(shown.note_questions.fixed_iss, None);

    let (status, _, lot) = send(&fx, &shown, lot_reply(true, "")).await?;
    assert_eq!(status, "validada_teste");
    for part in [
        "<TributacaoRPS>T</TributacaoRPS>",
        "<CodigoServico>03379</CodigoServico><AliquotaServicos>0.00</AliquotaServicos><ISSRetido>false</ISSRetido>",
        "<ValorFinalCobrado>1000.00</ValorFinalCobrado>",
        "<cClassTrib>200052</cClassTrib>",
    ] {
        assert!(lot.contains(part), "{part}\n{lot}");
    }
    let record = learned(&fx).await?;
    assert_eq!(record.fixed_iss_form, Some(FixedIssForm::Zero));
    assert!(record.fixed_iss_form_accepted_on.is_some() && record.fixed_iss_zero_refused_on.is_none());

    let again = preview(&fx).await?;
    assert!(rate_line(&again).contains("aceitou em um teste"));
    assert_eq!(again.settings_revision, shown.settings_revision + 1);
    let logged = db::query!(
        "SELECT COUNT(*) FROM activity_log
         WHERE firm_id = {fx.firm.id} AND action = 'finance.nfse.fixed_iss_form_answered'"
    )
    .scalar::<i64>()
    .await?;
    assert_eq!(logged, Some(1));
    Ok(())
}

/// 225 counts also behind another error, and nothing else says something about the rate.
#[laravel::test]
async fn after_225_a_person_chooses_five_percent_and_the_city_decides(app: Application) -> laravel::Result<()> {
    let fx = partnership(&app, "homologacao").await?;
    let early = answering(&fx, FixedIssForm::Five).await?;
    assert!(
        early
            .blocking_issues
            .join("\n")
            .contains("Teste primeiro a alíquota 0,00")
    );

    let (status, _, _) = send(&fx, &preview(&fx).await?, lot_refused(&["1206"])).await?;
    assert_eq!(
        (status.as_str(), learned(&fx).await?),
        ("rejeitada", FixedIssRecord::default())
    );
    let (status, code, _) = send(&fx, &preview(&fx).await?, lot_refused(&["1206", "225"])).await?;
    assert_eq!((status.as_str(), code.as_deref()), ("rejeitada", Some("225")));
    let record = learned(&fx).await?;
    assert!(record.fixed_iss_form.is_none() && record.fixed_iss_zero_refused_on.is_some());

    let asks = preview(&fx).await?;
    assert!(asks.note_questions.fixed_iss.is_some() && !asks.can_issue);
    assert!(asks.blocking_issues.join("\n").contains("Escolha na prévia"));
    let (status, _, lot) = send(&fx, &answering(&fx, FixedIssForm::Five).await?, lot_reply(true, "")).await?;
    assert_eq!(status, "validada_teste");
    assert!(lot.contains("<AliquotaServicos>0.05</AliquotaServicos><ISSRetido>false</ISSRetido>"));
    assert_eq!(learned(&fx).await?.fixed_iss_form, Some(FixedIssForm::Five));
    let settled = preview(&fx).await?;
    assert!(settled.can_issue && settled.note_questions.fixed_iss.is_none());
    assert!(rate_line(&settled).contains("0,05"));
    Ok(())
}

#[laravel::test]
async fn a_real_note_needs_the_accepted_form_and_shows_an_iss_that_is_not_zero(
    app: Application,
) -> laravel::Result<()> {
    let mut fx = partnership(&app, "producao").await?;
    let untested = preview(&fx).await?.blocking_issues;
    assert_eq!(untested.len(), 1, "{untested:?}");
    assert!(untested[0].contains("Antes da primeira nota real, faça um teste"));

    store_form(&fx, "five").await?;
    for (rps_number, iss, expected) in [(1, "0", None), (2, "50", Some("5000"))] {
        let note = Note {
            rps_number,
            iss,
            ..Note::default()
        };
        let (pfx, _) = test_certificate().await;
        let city = MockCity::start(&pfx, vec![not_found(), lot_accepted(rps_number, 321), found(&[note])]).await;
        let provider = city.released();
        let _guard = nfse::install_test_provider_for_firm(fx.firm.id, std::sync::Arc::new(provider.clone()));
        let doc = issue(&fx, &provider).await?;
        assert_eq!(doc.status, "autorizada");
        assert_eq!(doc.announced_iss_cents.as_deref(), Some("0"));
        assert_eq!(doc.differing_iss_cents.as_deref(), expected);
        new_invoice(&mut fx).await?;
    }
    Ok(())
}

/// Alert 208 says that the city used its own rate, so the test proves nothing about the form.
#[laravel::test]
async fn a_test_with_the_citys_own_rate_does_not_open_real_notes(app: Application) -> laravel::Result<()> {
    let fx = partnership(&app, "homologacao").await?;
    let (status, _, _) = send(&fx, &preview(&fx).await?, lot_reply(true, &lot_alert("208"))).await?;
    assert_eq!(
        (status.as_str(), learned(&fx).await?),
        ("validada_teste", FixedIssRecord::default())
    );
    assert!(rate_line(&preview(&fx).await?).contains("ainda não confirmada"));
    // Another alert says nothing about the rate.
    send(&fx, &preview(&fx).await?, lot_reply(true, &lot_alert("207"))).await?;
    assert_eq!(learned(&fx).await?.fixed_iss_form, Some(FixedIssForm::Zero));
    Ok(())
}

#[laravel::test]
async fn a_later_225_forgets_the_accepted_form(app: Application) -> laravel::Result<()> {
    let fx = partnership(&app, "homologacao").await?;
    send(&fx, &preview(&fx).await?, lot_reply(true, "")).await?;
    assert_eq!(learned(&fx).await?.fixed_iss_form, Some(FixedIssForm::Zero));
    send(&fx, &preview(&fx).await?, lot_refused(&["225"])).await?;
    let record = learned(&fx).await?;
    assert!(record.fixed_iss_form.is_none() && record.fixed_iss_form_accepted_on.is_none());
    assert!(record.fixed_iss_zero_refused_on.is_some());
    Ok(())
}

type StoredChange = fn(&mut FirmNfseSettings);

/// The settings can change while a request is on its way. Its answer is about the firm of the request.
#[laravel::test]
async fn an_answer_counts_only_for_the_settings_of_its_request(app: Application) -> laravel::Result<()> {
    let fx = partnership(&app, "homologacao").await?;
    let (_, _, lot) = send(&fx, &preview(&fx).await?, lot_reply(true, "")).await?;
    let (city, answer) = (SaoPauloNfseProvider::new(), LotAnswer::Validated { alerts: Vec::new() });
    let settings = nfse::get_settings(fx.firm.id).await?;
    let same = city.fixed_iss_lesson(&lot, &settings, &answer);
    assert_eq!(same, Some(FixedIssLesson::Accepted(FixedIssForm::Zero)));
    let changes: [(&str, StoredChange); 4] = [
        ("CNPJ", |s| s.cnpj = Some("11444777000161".to_owned())),
        ("registration", |s| {
            s.municipal_registration = Some("87654321".to_owned())
        }),
        ("service code", |s| s.municipal_service_code = Some("03220".to_owned())),
        ("regime", |s| s.reg_esp_trib = "0".to_owned()),
    ];
    for (what, change) in changes {
        let mut changed = settings.clone();
        change(&mut changed);
        assert_eq!(city.fixed_iss_lesson(&lot, &changed, &answer), None, "{what}");
    }
    Ok(())
}

type Change = fn(&mut UpdateNfseSettingsInput);

#[laravel::test]
async fn another_cnpj_registration_or_service_code_forgets_the_answers(app: Application) -> laravel::Result<()> {
    let fx = partnership(&app, "homologacao").await?;
    let changes: [(&str, Change, bool); 4] = [
        ("description only", |s| s.nbs_code = Some("113012000".to_owned()), true),
        ("CNPJ", |s| s.cnpj = Some("11444777000161".to_owned()), false),
        (
            "registration",
            |s| s.municipal_registration = Some("87654321".to_owned()),
            false,
        ),
        (
            "service code",
            |s| s.municipal_service_code = Some("03220".to_owned()),
            false,
        ),
    ];
    for (what, change, kept) in changes {
        nfse::save_settings(&fx.firm, &fx.admin, partnership_settings("homologacao")).await?;
        store_form(&fx, "five").await?;
        let mut settings = partnership_settings("homologacao");
        change(&mut settings);
        nfse::save_settings(&fx.firm, &fx.admin, settings).await?;
        let record = learned(&fx).await?;
        assert_eq!(record.fixed_iss_form.is_some(), kept, "{what}");
        assert_eq!(record.fixed_iss_zero_refused_on.is_some(), kept, "{what}");
    }
    Ok(())
}

/// A common firm also sends 5%, and that says nothing about a fixed ISS.
#[laravel::test]
async fn the_test_of_a_firm_without_fixed_iss_teaches_nothing(app: Application) -> laravel::Result<()> {
    let mut fx = city_firm(&app, "homologacao").await?;
    set_iss(fx.firm.id, Some(500), false).await?;
    new_invoice(&mut fx).await?;
    let (status, _, lot) = send(&fx, &preview(&fx).await?, lot_reply(true, "")).await?;
    assert_eq!(status, "validada_teste");
    assert!(lot.contains("<AliquotaServicos>0.05</AliquotaServicos><ISSRetido>false</ISSRetido>"));
    assert_eq!(learned(&fx).await?, FixedIssRecord::default());
    Ok(())
}

/// The form is asked for only after a refusal, so an answer that nobody asked for is not ignored in silence.
#[laravel::test]
async fn an_answer_to_a_question_that_is_not_asked_is_refused(app: Application) -> laravel::Result<()> {
    let fx = partnership(&app, "homologacao").await?;
    let shown = answering(&fx, FixedIssForm::Zero).await?;
    let (pfx, _) = test_certificate().await;
    let city = MockCity::start(&pfx, vec![]).await;
    let confirm = confirm_from_preview(&shown);
    let sent = nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm, &city.unreleased()).await;
    assert!(sent.is_err() && city.calls().is_empty());
    Ok(())
}
