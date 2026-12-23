//! What a national note carries and refuses, per tax regime, on both sides of 2027-01-01 (#459, ADR 0086).

use app::services::nfse::{
    self, FakeNfseProvider, GovernmentPurchase, NfsePreview, NfseTransportError, QueryDpsOutcome,
    UpdateNfseSettingsInput,
};
use app::support::money::Money;
use laravel::db;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;

use super::fixtures::{confirm_from_preview, national_settings, sao_paulo_simples_settings};
use super::lifecycle_and_http::{
    NfseFixture, emit_test_invoice_with_opts, setup_sao_paulo_simples_firm_and_emitted_invoice,
};
use super::recheck_high::emit_company_invoice_for_iss_test;
use super::routing_and_xsd::assert_valid_xsd;
use super::sao_paulo_city::city_client;
use super::sao_paulo_flow::client_of;

const DPS_XSD: &str = "tests/fixtures/nfse/xsd/1.02/DPS_v1.02.xsd";
const EARLIER_NOTE: &str = "410690222112223330001810000000000001261200001A7K05";

type Change = fn(&mut UpdateNfseSettingsInput);

fn travel(app: &Application, now: &str) -> laravel::Result<()> {
    app.travel_to(now.parse::<Timestamp>()?);
    Ok(())
}

/// A firm outside Simples in a national city, with an invoice of R$ 1.000,00 that withholds ISS, IRRF and CSRF.
async fn national_firm(app: &Application) -> laravel::Result<NfseFixture> {
    travel(app, "2026-12-22T15:00:00Z")?;
    let mut fx = setup_sao_paulo_simples_firm_and_emitted_invoice().await?;
    db::query!("UPDATE firms SET tax_regime = 'lucro_presumido', iss_retention_bps = 200 WHERE id = {fx.firm.id}")
        .update()
        .await?;
    fx.invoice_id = emit_company_invoice_for_iss_test(fx.firm.id, fx.admin.id).await?;
    nfse::save_settings(&fx.firm, &fx.admin, national_settings()).await?;
    nfse::save_client_details(fx.firm.id, client_of(&fx).await?, fx.admin.id, city_client()).await?;
    Ok(fx)
}

async fn preview(fx: &NfseFixture) -> laravel::Result<NfsePreview> {
    nfse::preview_for_invoice(fx.firm.id, fx.invoice_id).await
}

async fn issues_with(
    fx: &NfseFixture,
    mut settings: UpdateNfseSettingsInput,
    change: Change,
) -> laravel::Result<String> {
    change(&mut settings);
    nfse::save_settings(&fx.firm, &fx.admin, settings).await?;
    Ok(preview(fx).await?.blocking_issues.join("\n"))
}

async fn set_public_level(fx: &NfseFixture, level: &str) -> laravel::Result<()> {
    let mut client = city_client();
    client.public_body_level = Some(level.to_owned());
    nfse::save_client_details(fx.firm.id, client_of(fx).await?, fx.admin.id, client).await
}

/// Issues with the offline provider and returns the request it received.
async fn issued_xml(fx: &NfseFixture, purchase: Option<GovernmentPurchase>) -> laravel::Result<String> {
    let fake = FakeNfseProvider::new();
    let shown = preview(fx).await?;
    assert_eq!(shown.blocking_issues, Vec::<String>::new());
    let mut confirm = confirm_from_preview(&shown);
    confirm.purchase = purchase;
    let doc = nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm, &fake).await?;
    assert_eq!(doc.status, "autorizada");
    let xml = fake.recorded_emits().pop().expect("request").signed_xml;
    assert_valid_xsd(DPS_XSD, &xml);
    Ok(xml)
}

fn line<'a>(preview: &'a NfsePreview, label: &str) -> &'a str {
    let found = preview.provider_lines.iter().find(|line| line.label == label);
    &found.unwrap_or_else(|| panic!("no line {label}")).value
}

#[laravel::test]
async fn a_note_outside_simples_carries_every_value_the_layout_asks_for(app: Application) -> laravel::Result<()> {
    let fx = national_firm(&app).await?;
    let shown = preview(&fx).await?;
    assert_eq!(line(&shown, "PIS do escritório"), "R$ 6,50 (0,65% sobre R$ 1.000,00)");
    assert_eq!(
        line(&shown, "COFINS do escritório"),
        "R$ 30,00 (3,00% sobre R$ 1.000,00)"
    );
    assert_eq!(
        line(&shown, "Tributos aproximados"),
        "Federais 13,45%, estaduais 0,00%, municipais 2,00% (fonte: Tabela do contador, 01/12/2026)"
    );
    assert!(shown.client_questions.address && !shown.client_questions.personal_use);

    let xml = issued_xml(&fx, None).await?;
    for part in [
        "<CST>01</CST><vBCPisCofins>1000.00</vBCPisCofins><pAliqPis>0.65</pAliqPis><pAliqCofins>3.00</pAliqCofins>\
         <vPis>6.50</vPis><vCofins>30.00</vCofins><tpRetPisCofins>3</tpRetPisCofins>",
        "<vRetIRRF>15.00</vRetIRRF><vRetCSLL>46.50</vRetCSLL>",
        "<pTotTribFed>13.45</pTotTribFed><pTotTribEst>0.00</pTotTribEst><pTotTribMun>2.00</pTotTribMun>",
        "<end><endNac><cMun>3550308</cMun><CEP>01310000</CEP></endNac><xLgr>Rua Inventada</xLgr>",
        "<cIndOp>100301</cIndOp><valores>",
    ] {
        assert!(xml.contains(part), "{part}\n{xml}");
    }
    assert!(!xml.contains("<pAliq>") && !xml.contains("<tpEnteGov>"));
    Ok(())
}

#[laravel::test]
async fn tema_118_takes_the_withheld_iss_out_of_the_base(app: Application) -> laravel::Result<()> {
    let fx = national_firm(&app).await?;
    let mut settings = national_settings();
    settings.tax_rules.own_tax_base = Some("tema_118".to_owned());
    nfse::save_settings(&fx.firm, &fx.admin, settings).await?;
    // R$ 980,00 at 0.65% is R$ 6,37, and at 3% R$ 29,40.
    let xml = issued_xml(&fx, None).await?;
    assert!(xml.contains("<vBCPisCofins>980.00</vBCPisCofins>"), "{xml}");
    assert!(xml.contains("<vPis>6.37</vPis><vCofins>29.40</vCofins>"), "{xml}");
    Ok(())
}

#[laravel::test]
async fn tema_118_needs_the_iss_rate_when_the_client_withholds_none(app: Application) -> laravel::Result<()> {
    let mut fx = national_firm(&app).await?;
    db::query!("UPDATE firms SET iss_retention_bps = 0 WHERE id = {fx.firm.id}")
        .update()
        .await?;
    fx.invoice_id = emit_test_invoice_with_opts(fx.firm.id, fx.admin.id, "2026-12-01", false).await?;
    db::query!("SELECT 1 FROM invoices WHERE id = {fx.invoice_id} AND iss_cents = 0")
        .scalar::<i32>()
        .await?
        .expect("an invoice without withheld ISS");
    let unknown = issues_with(&fx, national_settings(), |s| {
        s.tax_rules.own_tax_base = Some("tema_118".to_owned());
        s.iss_rate_bps = None;
    })
    .await?;
    assert!(
        unknown.contains("a alíquota de ISS, que o Tema 118 desconta"),
        "{unknown}"
    );
    let known = issues_with(&fx, national_settings(), |s| {
        s.tax_rules.own_tax_base = Some("tema_118".to_owned());
        s.iss_rate_bps = Some(500);
    })
    .await?;
    assert!(!known.contains("alíquota de ISS"), "{known}");
    let shown = preview(&fx).await?;
    let gross = db::query!("SELECT gross_cents FROM invoices WHERE id = {fx.invoice_id}")
        .scalar::<i64>()
        .await?
        .expect("gross");
    let base = Money::brl(gross * 95 / 100).format_pt_br();
    assert!(line(&shown, "PIS do escritório").contains(&base), "{base}");
    Ok(())
}

#[laravel::test]
async fn each_missing_answer_outside_simples_refuses_the_note(app: Application) -> laravel::Result<()> {
    let fx = national_firm(&app).await?;
    let cases: [(Change, &str); 8] = [
        (|s| s.national_service_code = None, "código de tributação nacional"),
        (|s| s.own_pis_rate_bps = None, "alíquota de PIS"),
        (|s| s.own_pis_rate_bps = Some(0), "alíquota de PIS"),
        (|s| s.own_cofins_rate_bps = None, "alíquota de COFINS"),
        (|s| s.tax_rules.own_tax_base = None, "base de cálculo de PIS e COFINS"),
        (|s| s.tax_rules = Default::default(), "percentuais aproximados"),
        (
            |s| {
                s.ibscbs_c_ind_op = None;
                s.ibscbs_cst = None;
                s.ibscbs_c_class_trib = None;
            },
            "cClassTrib",
        ),
        (|_| {}, ""),
    ];
    for (change, expected) in cases {
        let issues = issues_with(&fx, national_settings(), change).await?;
        assert_eq!(issues.is_empty(), expected.is_empty(), "{expected}: {issues}");
        assert!(issues.contains(expected), "{expected}: {issues}");
    }
    db::query!("UPDATE finance_contact_documents SET address_encrypted = NULL WHERE firm_id = {fx.firm.id}")
        .update()
        .await?;
    let shown = preview(&fx).await?;
    assert!(shown.blocking_issues.join("\n").contains("endereço do cliente"));
    assert!(shown.client_details.is_some_and(|details| details.address.is_none()));
    Ok(())
}

#[laravel::test]
async fn outside_simples_the_last_note_goes_on_the_last_day_of_2026(app: Application) -> laravel::Result<()> {
    let fx = national_firm(&app).await?;
    // 23:59 in São Paulo is already 2027 in UTC.
    travel(&app, "2027-01-01T02:59:00Z")?;
    assert_eq!(preview(&fx).await?.blocking_issues, Vec::<String>::new());
    travel(&app, "2027-01-01T03:00:00Z")?;
    let issues = preview(&fx).await?.blocking_issues.join("\n");
    assert!(issues.contains("CBS e IBS são somados ao preço"), "{issues}");
    let confirm = confirm_from_preview(&preview(&fx).await?);
    let fake = FakeNfseProvider::new();
    let refused = nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm, &fake).await;
    assert!(refused.is_err() && fake.recorded_emits().is_empty());

    travel(&app, "2026-12-31T15:00:00Z")?;
    let next_year = emit_test_invoice_with_opts(fx.firm.id, fx.admin.id, "2027-01-01", false).await?;
    let issues = nfse::preview_for_invoice(fx.firm.id, next_year).await?.blocking_issues;
    assert!(
        issues.iter().any(|m| m.contains("A partir de 01/01/2027")),
        "{issues:?}"
    );
    Ok(())
}

#[laravel::test]
async fn a_simples_note_carries_the_effective_rate_of_its_own_month(app: Application) -> laravel::Result<()> {
    travel(&app, "2026-12-22T15:00:00Z")?;
    let fx = setup_sao_paulo_simples_firm_and_emitted_invoice().await?;
    let cases: [(Change, &str); 4] = [
        (
            |s| s.tax_rules.simples_effective_rate_month = Some("2026-11".to_owned()),
            "válida para 12/2026",
        ),
        (|s| s.tax_rules = Default::default(), "alíquota efetiva"),
        (|s| s.reg_ap_trib_sn = None, "E0166"),
        (|s| s.reg_ap_trib_sn = Some("2".to_owned()), "convênio ativo"),
    ];
    for (change, expected) in cases {
        let issues = issues_with(&fx, sao_paulo_simples_settings(), change).await?;
        assert!(issues.contains(expected), "{expected}: {issues}");
    }
    let outside_das = issues_with(&fx, sao_paulo_simples_settings(), |s| {
        s.reg_ap_trib_sn = Some("2".to_owned());
        s.municipality_convenio = "emissor_nacional".to_owned();
    })
    .await?;
    assert_eq!(outside_das, "");

    // A December note of a Simples firm has no IBS/CBS, so it can still go in January.
    nfse::save_settings(&fx.firm, &fx.admin, sao_paulo_simples_settings()).await?;
    travel(&app, "2027-01-05T15:00:00Z")?;
    let xml = issued_xml(&fx, None).await?;
    assert!(
        xml.contains("<totTrib><pTotTribSN>6.00</pTotTribSN></totTrib>"),
        "{xml}"
    );
    for absent in ["<IBSCBS>", "<tribFed>", "<pAliq>", "<end>"] {
        assert!(!xml.contains(absent), "{absent}: {xml}");
    }
    Ok(())
}

#[laravel::test]
async fn simples_waits_for_the_layout_from_2027_on(app: Application) -> laravel::Result<()> {
    travel(&app, "2026-12-22T15:00:00Z")?;
    let mut fx = setup_sao_paulo_simples_firm_and_emitted_invoice().await?;
    fx.invoice_id = emit_test_invoice_with_opts(fx.firm.id, fx.admin.id, "2027-01-01", false).await?;
    let january: Change = |s| s.tax_rules.simples_effective_rate_month = Some("2027-01".to_owned());
    let issues = issues_with(&fx, sao_paulo_simples_settings(), january).await?;
    assert!(issues.contains("layout oficial publicado"), "{issues}");
    assert!(issues.contains("como o escritório recolhe IBS e CBS"), "{issues}");
    let answered = issues_with(&fx, sao_paulo_simples_settings(), |s| {
        s.tax_rules.simples_effective_rate_month = Some("2027-01".to_owned());
        s.tax_rules.reg_ap_ibscbs_sn = Some("1".to_owned());
    })
    .await?;
    assert!(
        answered.contains("layout oficial publicado") && !answered.contains('\n'),
        "{answered}"
    );
    Ok(())
}

#[laravel::test]
async fn fixed_iss_and_withheld_taxes_do_not_go_with_simples(app: Application) -> laravel::Result<()> {
    let fx = national_firm(&app).await?;
    db::query!("UPDATE firms SET tax_regime = 'simples_nacional' WHERE id = {fx.firm.id}")
        .update()
        .await?;
    let issues = issues_with(&fx, sao_paulo_simples_settings(), |_| {}).await?;
    assert!(issues.contains("impostos retidos na fonte"), "{issues}");

    for regime in ["1", "2", "3"] {
        let mut fixed = sao_paulo_simples_settings();
        fixed.reg_ap_trib_sn = Some(regime.to_owned());
        fixed.reg_esp_trib = "6".to_owned();
        assert!(
            nfse::save_settings(&fx.firm, &fx.admin, fixed).await.is_err(),
            "{regime}"
        );
    }
    // Settings stored before the rule are refused when the note is issued.
    db::query!("UPDATE firm_nfse_settings SET reg_esp_trib = '6' WHERE firm_id = {fx.firm.id}")
        .update()
        .await?;
    let issues = preview(&fx).await?.blocking_issues.join("\n");
    assert!(issues.contains("não recolhe ISS fixo"), "{issues}");
    Ok(())
}

#[laravel::test]
async fn a_public_body_needs_its_government_and_the_kind_of_purchase(app: Application) -> laravel::Result<()> {
    let fx = national_firm(&app).await?;
    let marked = emit_test_invoice_with_opts(fx.firm.id, fx.admin.id, "2026-12-01", true).await?;
    let issues = nfse::preview_for_invoice(fx.firm.id, marked)
        .await?
        .blocking_issues
        .join("\n");
    assert!(issues.contains("E0903"), "{issues}");

    set_public_level(&fx, "2").await?;
    let shown = preview(&fx).await?;
    assert_eq!(line(&shown, "Cliente é órgão público"), "Estado");
    assert!(shown.client_questions.purchase && shown.can_issue);
    let fake = FakeNfseProvider::new();
    let confirm = confirm_from_preview(&shown);
    let refused = nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm, &fake).await;
    assert!(refused.is_err() && fake.recorded_emits().is_empty());

    let purchase = GovernmentPurchase::parse(Some("3"), Some(EARLIER_NOTE))?;
    let xml = issued_xml(&fx, purchase).await?;
    let group = format!(
        "<cIndOp>100301</cIndOp><tpOper>3</tpOper><gRefNFSe><refNFSe>{EARLIER_NOTE}</refNFSe></gRefNFSe><tpEnteGov>2</tpEnteGov>"
    );
    assert!(xml.contains(&group), "{xml}");
    Ok(())
}

#[laravel::test]
async fn a_state_owned_company_is_not_a_public_body(app: Application) -> laravel::Result<()> {
    let fx = national_firm(&app).await?;
    set_public_level(&fx, "0").await?;
    let shown = preview(&fx).await?;
    assert!(shown.client_questions.public_body && !shown.client_questions.purchase);
    // An answer nobody asked for is left out.
    let xml = issued_xml(&fx, GovernmentPurchase::parse(Some("1"), None)?).await?;
    assert!(!xml.contains("<tpOper>") && !xml.contains("<tpEnteGov>"), "{xml}");
    Ok(())
}

#[test]
fn only_a_payment_apart_from_the_service_needs_the_earlier_note() {
    let parse = |kind: &str, key: Option<&str>| GovernmentPurchase::parse(Some(kind), key);
    for kind in ["1", "4", "5"] {
        assert_eq!(parse(kind, Some(EARLIER_NOTE)).unwrap(), parse(kind, None).unwrap());
    }
    for kind in ["2", "3"] {
        assert!(parse(kind, Some(EARLIER_NOTE)).unwrap().is_some());
        assert!(parse(kind, None).is_err() && parse(kind, Some("123")).is_err());
    }
    assert!(parse("6", None).is_err());
    assert_eq!(GovernmentPurchase::parse(Some(" "), None).unwrap(), None);
}

#[laravel::test]
async fn a_request_already_signed_is_sent_again_in_2027(app: Application) -> laravel::Result<()> {
    let fx = national_firm(&app).await?;
    let fake = FakeNfseProvider::new();
    let _guard = nfse::install_test_provider_for_firm(fx.firm.id, std::sync::Arc::new(fake.clone()));
    let confirm = confirm_from_preview(&preview(&fx).await?);
    fake.push_emit(Err(NfseTransportError::Timeout));
    nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm, &fake).await?;
    fake.push_query(Ok(QueryDpsOutcome::NotFound));
    nfse::reconcile_uncertain(fx.firm.id, fx.invoice_id, &fx.admin).await?;

    travel(&app, "2027-01-05T15:00:00Z")?;
    let shown = preview(&fx).await?;
    assert_eq!(shown.blocking_issues, Vec::<String>::new());
    assert!(line(&shown, "Reenvio").contains("mesmo pedido"));
    nfse::issue_for_invoice(
        fx.firm.id,
        fx.invoice_id,
        &fx.admin,
        &confirm_from_preview(&shown),
        &fake,
    )
    .await?;
    let sent = fake.recorded_emits();
    assert_eq!((sent.len(), &sent[0].signed_xml), (2, &sent[1].signed_xml));
    Ok(())
}

#[test]
fn an_expired_cancellation_says_what_to_do_next() {
    let plain = nfse::errors::explain_rejection("E0822", "");
    assert!(plain.message.contains("continua válida"));
    for step in ["e101103", "prefeitura", "730 dias"] {
        assert!(plain.guidance.contains(step), "{}", plain.guidance);
    }
}
