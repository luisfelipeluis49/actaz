//! What a São Paulo note carries, refuses and shows under the new consumption taxes (#459, ADR 0086).

use app::services::nfse::sao_paulo::refusals::is_issue_refusal;
use app::services::nfse::{self, GovernmentPurchase, NfsePreview, UpdateNfseSettingsInput};
use laravel::db;
use laravel::testing::prelude::*;

use crate::common::finance::as_old_invoice;

use super::fixtures::{COMPETENCE, confirm_from_preview, set_iss, start_rules_on, travel};
use super::invoice_to_note::{company_draft, emit};
use super::lifecycle_and_http::NfseFixture;
use super::recheck_high::emit_company_invoice_for_iss_test;
use super::routing_and_xsd::assert_valid_xsd;
use super::sao_paulo_city::{MockCity, SEND, city_client, found, lot_reply, not_found, test_certificate};
use super::sao_paulo_flow::{city_firm, client_of};
use super::sao_paulo_settings::issues_with;

const EARLIER_NOTE: &str = "35503081211222333000181000000000032127030000000017";

async fn preview(fx: &NfseFixture) -> laravel::Result<NfsePreview> {
    nfse::preview_for_invoice(fx.firm.id, fx.invoice_id).await
}

async fn issues_of(fx: &NfseFixture) -> laravel::Result<Vec<String>> {
    Ok(preview(fx).await?.blocking_issues)
}

async fn set_public_level(fx: &NfseFixture, level: Option<&str>) -> laravel::Result<()> {
    let client_id = client_of(fx).await?;
    db::query!("UPDATE finance_contact_documents SET public_body_level = {level} WHERE contact_id = {client_id}")
        .update()
        .await?;
    Ok(())
}

/// Another invoice for the firm. A withheld ISS would add the check of its amount to every change of the rules.
async fn invoice_without_withheld_iss(fx: &mut NfseFixture, rate_bps: i32, competence: &str) -> laravel::Result<()> {
    set_iss(fx.firm.id, Some(rate_bps), false).await?;
    fx.invoice_id = emit_company_invoice_for_iss_test(fx.firm.id, fx.admin.id, competence).await?;
    let client_id = client_of(fx).await?;
    nfse::save_client_details(fx.firm.id, client_id, fx.admin.id, city_client()).await?;
    Ok(())
}

fn line<'a>(preview: &'a NfsePreview, label: &str) -> &'a str {
    let found = preview.provider_lines.iter().find(|line| line.label == label);
    &found.unwrap_or_else(|| panic!("no line {label}")).value
}

/// The lot that a firm in test mode sends to the played city.
async fn validated_lot(fx: &NfseFixture, purchase: Option<GovernmentPurchase>) -> laravel::Result<String> {
    let (pfx, _) = test_certificate().await;
    let city = MockCity::start(&pfx, vec![lot_reply(true, "")]).await;
    let shown = preview(fx).await?;
    assert_eq!(shown.blocking_issues, Vec::<String>::new());
    let mut confirm = confirm_from_preview(&shown);
    confirm.purchase = purchase;
    let doc = nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm, &city.unreleased()).await?;
    assert_eq!(doc.status, "validada_teste");
    let xml = city.calls().remove(0).message;
    if let Ok(dir) = std::env::var("SP_NFSE_SCHEMAS_DIR") {
        assert_valid_xsd(&format!("{dir}/PedidoEnvioLoteRPS_v02.xsd"), &xml);
    }
    Ok(xml)
}

/// The worked example of the national note (`national_tax.rs`): the same invoice has the same split, and the client
/// pays exactly the fee. The city gets the fee alone.
#[laravel::test]
async fn the_split_is_the_one_of_the_national_note_and_the_request_carries_the_fee(
    app: Application,
) -> laravel::Result<()> {
    let fx = city_firm(&app, "homologacao").await?;
    let shown = preview(&fx).await?;
    let split = shown.fee_split.as_ref().expect("split");
    assert_eq!(
        [
            &split.service_cents,
            &split.cbs_cents,
            &split.ibs_cents,
            &split.total_cents,
            &split.shortfall_cents
        ],
        ["93473", "6465", "62", "100000", "0"]
    );
    assert!(split.divided_by_authority);
    assert_eq!(shown.amounts.iss_cents, "4674");
    assert_eq!(
        line(&shown, "ISS pela conta do ActaZ"),
        "R$ 46,74 (5,00% sobre R$ 934,73)"
    );
    let city = line(&shown, "Cálculo da prefeitura");
    for part in [
        "pode chegar a outro ISS",
        "o ISS da nota será R$ 50,00",
        "descontou R$ 46,74 de ISS retido",
    ] {
        assert!(city.contains(part), "{part}: {city}");
    }
    assert!(line(&shown, "IBS e CBS").contains("redução de 30% confirmada em "));

    assert_request_carries_the_fee(&validated_lot(&fx, None).await?);
    Ok(())
}

fn assert_request_carries_the_fee(xml: &str) {
    for part in [
        "<DataEmissao>2027-03-05</DataEmissao>",
        "<ValorPIS>0</ValorPIS><ValorCOFINS>0</ValorCOFINS>",
        "<ValorIR>15.00</ValorIR><ValorCSLL>0.00</ValorCSLL>",
        "<AliquotaServicos>0.05</AliquotaServicos><ISSRetido>true</ISSRetido>",
        "<RetencaoPisCofins>0</RetencaoPisCofins><ValorFinalCobrado>1000.00</ValorFinalCobrado>",
        "<cIndOp>100301</cIndOp><indDest>0</indDest>",
        "<cClassTrib>200052</cClassTrib>",
    ] {
        assert!(xml.contains(part), "{part}\n{xml}");
    }
}

/// At 3% of ISS no service value gives R$ 1.000,00. The note still has the whole fee as its total.
#[laravel::test]
async fn a_cent_that_the_split_cannot_reach_does_not_change_the_total_of_the_note(
    app: Application,
) -> laravel::Result<()> {
    let mut fx = city_firm(&app, "homologacao").await?;
    invoice_without_withheld_iss(&mut fx, 300, COMPETENCE).await?;
    let full = |s: &mut UpdateNfseSettingsInput| {
        s.ibscbs_cst = Some("000".to_owned());
        s.ibscbs_c_class_trib = Some("000001".to_owned());
        s.tax_rules.confirm_ibscbs_reduction = false;
    };
    assert_eq!(issues_with(&fx, full).await?.1, "");
    let shown = preview(&fx).await?;
    let split = shown.fee_split.as_ref().expect("split");
    assert_eq!(
        (split.total_cents.as_str(), split.shortfall_cents.as_str()),
        ("100000", "1")
    );
    assert!(!line(&shown, "Cálculo da prefeitura").contains("ISS retido"));
    let xml = validated_lot(&fx, None).await?;
    assert!(xml.contains("<ValorFinalCobrado>1000.00</ValorFinalCobrado>"));
    let announced = db::query!("SELECT announced_total_cents FROM nfse_documents WHERE invoice_id = {fx.invoice_id}")
        .scalar::<Option<i64>>()
        .await?
        .flatten();
    assert_eq!(announced, Some(100_000));
    Ok(())
}

/// One date for every provider: the refusal follows it, by the month of the service and by the day of the note.
#[laravel::test]
async fn nothing_is_issued_before_the_first_day_of_the_rules(app: Application) -> laravel::Result<()> {
    let mut fx = city_firm(&app, "homologacao").await?;
    invoice_without_withheld_iss(&mut fx, 500, COMPETENCE).await?;
    // 23:59 in São Paulo is already the next day in UTC.
    travel(&app, "2027-03-01T02:59:00Z")?;
    let refused = |day: &str| {
        vec![format!(
            "O ActaZ emite em São Paulo só notas de serviços a partir de {day}. Emita esta nota no portal da prefeitura e registre-a manualmente na fatura."
        )]
    };
    assert_eq!(issues_of(&fx).await?, refused("01/03/2027"));
    assert_eq!(
        preview(&fx).await?.route.provider().map(|kind| kind.code()),
        Some("sao_paulo")
    );
    travel(&app, "2027-03-01T03:00:00Z")?;
    assert_eq!(issues_of(&fx).await?, Vec::<String>::new());
    start_rules_on(&app, "2027-04-01").await;
    assert_eq!(issues_of(&fx).await?, refused("01/04/2027"));
    assert_eq!(preview(&fx).await?.fee_split, None);
    Ok(())
}

/// The city takes the RPS date as the day of the service, and an invoice knows only the month.
#[laravel::test]
async fn an_earlier_month_needs_its_day_and_a_year_without_rates_is_refused(app: Application) -> laravel::Result<()> {
    let mut fx = city_firm(&app, "homologacao").await?;
    travel(&app, "2027-04-01T15:00:00Z")?;
    let issues = issues_of(&fx).await?;
    assert_eq!(issues.len(), 1, "{issues:?}");
    assert!(issues[0].contains("Informe na prévia o dia do serviço"), "{issues:?}");

    travel(&app, "2028-01-25T15:00:00Z")?;
    invoice_without_withheld_iss(&mut fx, 500, "2028-01-01").await?;
    let shown = preview(&fx).await?;
    let issues = shown.blocking_issues.join("\n");
    assert!(
        issues.contains("alíquotas de CBS e IBS de 2028") && issues.contains("Emita no portal da prefeitura"),
        "{issues}"
    );
    assert_eq!(shown.fee_split, None);
    Ok(())
}

#[laravel::test]
async fn an_unknown_answer_or_an_unconfirmed_reduction_is_never_sent(app: Application) -> laravel::Result<()> {
    let fx = city_firm(&app, "homologacao").await?;
    set_public_level(&fx, None).await?;
    let shown = preview(&fx).await?;
    assert!(shown.client_questions.public_body && !shown.client_questions.purchase);
    let issues = shown.blocking_issues.join("\n");
    assert!(issues.contains("órgão público e de qual ente"), "{issues}");
    assert!(!issues.contains("E0903"), "a rule of the national system: {issues}");
    set_public_level(&fx, Some("0")).await?;

    for class in ["200052", "200028"] {
        db::query!(
            "UPDATE firm_nfse_settings SET ibscbs_reduction_confirmed_at = NULL, ibscbs_reduction_confirmed_by = NULL,
                ibscbs_c_class_trib = {class} WHERE firm_id = {fx.firm.id}"
        )
        .update()
        .await?;
        let shown = preview(&fx).await?;
        assert!(
            shown.blocking_issues.join("\n").contains("não podem ser usados"),
            "{class}"
        );
        assert_eq!(shown.fee_split, None);
    }
    Ok(())
}

#[laravel::test]
async fn an_unmatched_fixed_iss_and_the_old_contributions_are_refused(app: Application) -> laravel::Result<()> {
    let fx = city_firm(&app, "homologacao").await?;
    as_old_invoice(fx.firm.id, fx.invoice_id).await?;
    let issues = issues_of(&fx).await?;
    assert_eq!(issues.len(), 1, "{issues:?}");
    assert!(issues[0].contains("reteve PIS, COFINS e CSLL juntos") && issues[0].contains("portal da prefeitura"));

    // The invoicing settings and the ones of the note must agree.
    db::query!("UPDATE firms SET iss_fixo = TRUE WHERE id = {fx.firm.id}")
        .update()
        .await?;
    let issues = issues_of(&fx).await?.join("\n");
    assert!(issues.contains("Divergência de ISS fixo"), "{issues}");
    Ok(())
}

/// The state answered before the invoice, so its own IRRF of 4.8% is on it (#479).
async fn invoice_paid_by_a_state(fx: &mut NfseFixture) -> laravel::Result<()> {
    set_iss(fx.firm.id, Some(500), false).await?;
    fx.invoice_id = company_draft(fx, 100_000, COMPETENCE).await?;
    let mut details = city_client();
    details.set_payer(Some("2"), Some(false))?;
    nfse::save_client_details(fx.firm.id, client_of(fx).await?, fx.admin.id, details).await?;
    emit(fx, fx.invoice_id, "2027-03-05").await?;
    Ok(())
}

/// The reducer and the shares of the buyer's government are the ones of the national note.
#[laravel::test]
async fn a_public_body_sends_its_government_and_the_kind_of_purchase(app: Application) -> laravel::Result<()> {
    let mut fx = city_firm(&app, "homologacao").await?;
    invoice_paid_by_a_state(&mut fx).await?;
    let shown = preview(&fx).await?;
    assert_eq!(line(&shown, "Cliente é órgão público"), "Estado");
    assert_eq!(shown.amounts.irrf_cents, "4800");
    assert!(
        shown.client_questions.purchase && shown.can_issue,
        "{:?}",
        shown.blocking_issues
    );
    let split = shown.fee_split.as_ref().expect("split");
    // 10,4% x 70% x 60,3% = 4,3898% of CBS, and 0,0422% of IBS for the state.
    assert_eq!(
        [&split.service_cents, &split.cbs_cents, &split.ibs_cents],
        ["95960", "4002", "38"]
    );

    let (pfx, _) = test_certificate().await;
    let city = MockCity::start(&pfx, vec![]).await;
    let confirm = confirm_from_preview(&shown);
    let unanswered = nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm, &city.unreleased()).await;
    assert!(unanswered.is_err() && city.calls().is_empty());

    let xml = validated_lot(&fx, GovernmentPurchase::parse(Some("3"), Some(EARLIER_NOTE))?).await?;
    let group = format!(
        "<cIndOp>100301</cIndOp><tpOper>3</tpOper><gRefNFSe><refNFSe>{EARLIER_NOTE}</refNFSe></gRefNFSe><tpEnteGov>2</tpEnteGov><indDest>0</indDest>"
    );
    assert!(xml.contains(&group), "{xml}");
    for code in ["240", "283", "295", "297", "298", "619", "634", "635", "642"] {
        assert!(is_issue_refusal(code), "{code} creates nothing");
    }
    Ok(())
}

/// No rule about its contents applies to a request that was signed before, not even another start date.
#[laravel::test]
async fn a_request_already_signed_is_sent_again_after_the_settings_changed(app: Application) -> laravel::Result<()> {
    let mut fx = city_firm(&app, "producao").await?;
    invoice_without_withheld_iss(&mut fx, 500, COMPETENCE).await?;
    let (pfx, _) = test_certificate().await;
    let silent = super::sao_paulo_city::Reply::Http(503);
    let accepted = super::sao_paulo_city::lot_accepted(1, 321);
    let note = found(&[super::sao_paulo_city::Note::default()]);
    let city = MockCity::start(
        &pfx,
        vec![not_found(), silent, not_found(), not_found(), accepted, note],
    )
    .await;
    let provider = city.released();
    let _guard = nfse::install_test_provider_for_firm(fx.firm.id, std::sync::Arc::new(provider.clone()));
    let confirm = confirm_from_preview(&preview(&fx).await?);
    nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm, &provider).await?;
    let doc = nfse::reconcile_uncertain(fx.firm.id, fx.invoice_id, &fx.admin).await?;
    assert_eq!(doc.status, "nao_localizada");

    start_rules_on(&app, "2027-04-01").await;
    set_public_level(&fx, None).await?;
    let shown = preview(&fx).await?;
    assert_eq!(shown.blocking_issues, Vec::<String>::new());
    let confirm = confirm_from_preview(&shown);
    let doc = nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm, &provider).await?;
    assert_eq!(doc.status, "autorizada");
    let calls = city.calls().into_iter().filter(|call| call.action == SEND);
    let lots: Vec<String> = calls.map(|call| call.message).collect();
    assert_eq!((lots.len(), &lots[0]), (2, &lots[1]));
    Ok(())
}
