//! What a national note carries, refuses and shows under the rules of 2027 (#459, ADR 0086).

use app::services::nfse::{
    self, AuthorizedNote, EmitDpsOutcome, FakeNfseProvider, GovernmentPurchase, NfsePreview, NfseTransportError,
    QueryDpsOutcome, UpdateNfseSettingsInput,
};
use laravel::db;
use laravel::testing::prelude::*;

use super::fixtures::{
    COMPETENCE, SERVICE_CENTS, confirm_from_preview, national_fixture, national_settings, simples_settings, travel,
};
use super::lifecycle_and_http::{NfseFixture, TAKER_CNPJ, TEST_CNPJ, emit_test_invoice_with_opts};
use super::recheck_high::emit_company_invoice_for_iss_test;
use super::routing_and_xsd::assert_valid_xsd;
use super::sao_paulo_city::city_client;
use super::sao_paulo_flow::client_of;

const DPS_XSD: &str = "tests/fixtures/nfse/xsd/1.02/DPS_v1.02.xsd";
const EARLIER_NOTE: &str = "410690222112223330001810000000000001270100001A7K05";

type Change = fn(&mut UpdateNfseSettingsInput);

/// The fixture with an invoice to a company that withholds ISS (R$ 50,00) and IRRF (R$ 15,00).
async fn national_firm(app: &Application) -> laravel::Result<NfseFixture> {
    let mut fx = national_fixture(app).await?;
    db::query!("UPDATE firms SET iss_retention_bps = 500 WHERE id = {fx.firm.id}")
        .update()
        .await?;
    fx.invoice_id = emit_company_invoice_for_iss_test(fx.firm.id, fx.admin.id, COMPETENCE).await?;
    without_social_contributions(fx.invoice_id).await?;
    set_public_level(&fx, Some("0")).await?;
    Ok(fx)
}

/// Invoicing still withholds the 4.65% that ended with 2026, and a note cannot carry it.
async fn without_social_contributions(invoice_id: i64) -> laravel::Result<()> {
    db::transaction(async |tx| {
        tx.query("ALTER TABLE invoices DISABLE TRIGGER USER")
            .statement()
            .await?;
        tx.query("UPDATE invoices SET net_cents = net_cents + csrf_cents, csrf_cents = 0 WHERE id = $1")
            .bind(invoice_id)
            .update()
            .await?;
        tx.query("ALTER TABLE invoices ENABLE TRIGGER USER").statement().await?;
        Ok(())
    })
    .await
}

async fn preview(fx: &NfseFixture) -> laravel::Result<NfsePreview> {
    nfse::preview_for_invoice(fx.firm.id, fx.invoice_id).await
}

async fn issues_of(fx: &NfseFixture) -> laravel::Result<String> {
    Ok(preview(fx).await?.blocking_issues.join("\n"))
}

async fn issues_with(
    fx: &NfseFixture,
    mut settings: UpdateNfseSettingsInput,
    change: Change,
) -> laravel::Result<String> {
    change(&mut settings);
    nfse::save_settings(&fx.firm, &fx.admin, settings).await?;
    issues_of(fx).await
}

async fn set_public_level(fx: &NfseFixture, level: Option<&str>) -> laravel::Result<()> {
    let client_id = client_of(fx).await?;
    let mut client = city_client();
    client.public_body_level = level.map(str::to_owned);
    nfse::save_client_details(fx.firm.id, client_id, fx.admin.id, client).await
}

fn reduced(settings: &mut UpdateNfseSettingsInput) {
    settings.ibscbs_cst = Some("200".to_owned());
    settings.ibscbs_c_class_trib = Some("200052".to_owned());
    settings.tax_rules.confirm_ibscbs_reduction = true;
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

/// Service value, CBS, IBS, total and what is missing to the fee.
fn split_of(preview: &NfsePreview) -> [&str; 5] {
    let split = preview.fee_split.as_ref().expect("split");
    [
        &split.service_cents,
        &split.cbs_cents,
        &split.ibs_cents,
        &split.total_cents,
        &split.shortfall_cents,
    ]
}

#[laravel::test]
async fn the_agreed_fee_is_split_and_the_client_pays_exactly_it(app: Application) -> laravel::Result<()> {
    let fx = national_firm(&app).await?;
    assert_eq!(issues_with(&fx, national_settings(), reduced).await?, "");
    let shown = preview(&fx).await?;
    assert_eq!(split_of(&shown), ["93473", "6465", "62", "100000", "0"]);
    assert_eq!(
        line(&shown, "ISS da nota"),
        "R$ 46,74 (5,00% sobre R$ 934,73). O Sistema Nacional calcula com a alíquota da prefeitura; confira se é a \
         mesma. A fatura retém R$ 50,00, calculado sobre o valor combinado."
    );
    assert_eq!(
        line(&shown, "Tributos aproximados"),
        "Federais 13,45%, estaduais 0,00%, municipais 2,00% (fonte: Tabela do contador, 01/12/2026)"
    );
    let xml = issued_xml(&fx, None).await?;
    for part in [
        "<opSimpNac>1</opSimpNac><regEspTrib>0</regEspTrib>",
        "<vServ>934.73</vServ>",
        "<tpRetISSQN>2</tpRetISSQN></tribMun><tribFed><vRetIRRF>15.00</vRetIRRF></tribFed>",
        "<pTotTribFed>13.45</pTotTribFed><pTotTribEst>0.00</pTotTribEst><pTotTribMun>2.00</pTotTribMun>",
        "<end><endNac><cMun>3550308</cMun><CEP>01310000</CEP></endNac><xLgr>Rua Inventada</xLgr>",
        "<cIndOp>100301</cIndOp><valores><trib><CST>200</CST><cClassTrib>200052</cClassTrib><gIBSCBS></gIBSCBS>",
    ] {
        assert!(xml.contains(part), "{part}\n{xml}");
    }
    for absent in ["<pAliq>", "<tpEnteGov>", "piscofins", "tpRetPisCofins", "vRetCSLL"] {
        assert!(!xml.contains(absent), "{absent}\n{xml}");
    }
    let gross = db::query!("SELECT gross_cents FROM invoices WHERE id = {fx.invoice_id}")
        .scalar::<i64>()
        .await?;
    assert_eq!(gross, Some(100_000), "the invoice never changes");
    Ok(())
}

#[laravel::test]
async fn a_fixed_iss_leaves_no_iss_in_the_split_and_goes_with_ibs_and_cbs(app: Application) -> laravel::Result<()> {
    let fx = national_fixture(&app).await?;
    db::query!("UPDATE firms SET iss_fixo = TRUE WHERE id = {fx.firm.id}")
        .update()
        .await?;
    let issues = issues_with(&fx, national_settings(), |s| {
        s.reg_esp_trib = "6".to_owned();
        s.iss_rate_bps = None;
    })
    .await?;
    assert_eq!(issues, "");
    let shown = preview(&fx).await?;
    // 1.000,00 / 1,105 = 904,98.
    assert_eq!(split_of(&shown), ["90498", "9412", "90", "100000", "0"]);
    assert!(line(&shown, "ISS da nota").starts_with("ISS fixo"));
    let xml = issued_xml(&fx, None).await?;
    assert!(
        xml.contains("<regEspTrib>6</regEspTrib>") && xml.contains("<IBSCBS>"),
        "{xml}"
    );
    assert!(xml.contains("<tpRetISSQN>1</tpRetISSQN>"), "{xml}");
    Ok(())
}

#[laravel::test]
async fn each_missing_answer_refuses_the_note(app: Application) -> laravel::Result<()> {
    let fx = national_firm(&app).await?;
    let cases: [(Change, &str); 4] = [
        (|s| s.national_service_code = None, "código de tributação nacional"),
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

/// An invoice that withheld ISS keeps the rate it was issued with; any other one needs the rate of the settings.
#[laravel::test]
async fn without_the_citys_iss_rate_there_is_no_split_and_no_note(app: Application) -> laravel::Result<()> {
    let fx = national_fixture(&app).await?;
    let changes: [Change; 3] = [
        |s| s.iss_rate_bps = None,
        |s| s.iss_rate_bps = Some(0),
        |s| s.iss_rate_bps = Some(501),
    ];
    for change in changes {
        let issues = issues_with(&fx, national_settings(), change).await?;
        assert!(issues.contains("alíquota de ISS da prefeitura"), "{issues}");
        assert_eq!(preview(&fx).await?.fee_split, None);
    }
    assert_eq!(issues_with(&fx, national_settings(), |_| {}).await?, "");
    Ok(())
}

/// Stored codes go out only as the full rate, or as the reduction that an administrator confirmed.
#[laravel::test]
async fn an_unconfirmed_reduction_or_another_class_is_never_sent(app: Application) -> laravel::Result<()> {
    let fx = national_fixture(&app).await?;
    for class in ["200052", "200028"] {
        db::query!(
            "UPDATE firm_nfse_settings SET ibscbs_cst = '200', ibscbs_c_class_trib = {class} WHERE firm_id = {fx.firm.id}"
        )
        .update()
        .await?;
        let shown = preview(&fx).await?;
        let issues = shown.blocking_issues.join("\n");
        assert!(issues.contains("não podem ser usados"), "{class}: {issues}");
        assert_eq!(shown.fee_split, None);
        let fake = FakeNfseProvider::new();
        let confirm = confirm_from_preview(&shown);
        let refused = nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm, &fake).await;
        assert!(refused.is_err() && fake.recorded_emits().is_empty());
    }
    Ok(())
}

#[laravel::test]
async fn national_notes_start_on_the_first_day_of_2027(app: Application) -> laravel::Result<()> {
    let mut fx = national_fixture(&app).await?;
    assert_eq!(issues_of(&fx).await?, "");
    // 23:59 in São Paulo is already 2027 in UTC.
    travel(&app, "2027-01-01T02:59:00Z")?;
    assert!(issues_of(&fx).await?.contains("a partir de 01/01/2027"));
    let confirm = confirm_from_preview(&preview(&fx).await?);
    let fake = FakeNfseProvider::new();
    let refused = nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm, &fake).await;
    assert!(refused.is_err() && fake.recorded_emits().is_empty());
    travel(&app, "2027-01-01T03:00:00Z")?;
    assert_eq!(issues_of(&fx).await?, "");

    fx.invoice_id = emit_test_invoice_with_opts(fx.firm.id, fx.admin.id, "2026-12-01", false).await?;
    let issues = issues_of(&fx).await?;
    assert!(issues.contains("registre-a manualmente"), "{issues}");
    assert_eq!(preview(&fx).await?.fee_split, None);
    Ok(())
}

#[laravel::test]
async fn a_year_without_rates_refuses_the_note(app: Application) -> laravel::Result<()> {
    let mut fx = national_fixture(&app).await?;
    travel(&app, "2028-01-25T15:00:00Z")?;
    // The rates follow the month of the service, not the day of the note.
    assert_eq!(issues_of(&fx).await?, "");
    fx.invoice_id = emit_test_invoice_with_opts(fx.firm.id, fx.admin.id, "2028-01-01", false).await?;
    let shown = preview(&fx).await?;
    let issues = shown.blocking_issues.join("\n");
    assert!(issues.contains("alíquotas de CBS e IBS de 2028"), "{issues}");
    assert_eq!(shown.fee_split, None);
    Ok(())
}

#[laravel::test]
async fn simples_waits_for_the_published_layout(app: Application) -> laravel::Result<()> {
    let fx = national_fixture(&app).await?;
    db::query!("UPDATE firms SET tax_regime = 'simples_nacional' WHERE id = {fx.firm.id}")
        .update()
        .await?;
    for answer in ["1", "2", "3"] {
        let mut settings = simples_settings();
        settings.tax_rules.reg_ap_ibscbs_sn = Some(answer.to_owned());
        let saved = nfse::save_settings(&fx.firm, &fx.admin, settings).await?;
        assert_eq!(saved.tax_rules.reg_ap_ibscbs_sn.as_deref(), Some(answer));
        let shown = preview(&fx).await?;
        assert_eq!(shown.blocking_issues.len(), 1, "{:?}", shown.blocking_issues);
        assert!(shown.blocking_issues[0].contains("não publicou o layout"));
        assert_eq!(shown.fee_split, None);
    }
    let confirm = confirm_from_preview(&preview(&fx).await?);
    let fake = FakeNfseProvider::new();
    let refused = nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm, &fake).await;
    assert!(refused.is_err() && fake.recorded_emits().is_empty());
    Ok(())
}

/// PIS and COFINS ended with 2026, and invoicing still withholds them together with CSLL.
#[laravel::test]
async fn an_invoice_that_withholds_the_old_contributions_is_refused(app: Application) -> laravel::Result<()> {
    let mut fx = national_firm(&app).await?;
    fx.invoice_id = emit_company_invoice_for_iss_test(fx.firm.id, fx.admin.id, COMPETENCE).await?;
    set_public_level(&fx, Some("0")).await?;
    let issues = issues_of(&fx).await?;
    assert!(issues.contains("PIS e COFINS acabaram em 31/12/2026"), "{issues}");
    assert!(!issues.contains('\n'), "{issues}");
    Ok(())
}

#[laravel::test]
async fn a_public_body_needs_its_government_and_the_kind_of_purchase(app: Application) -> laravel::Result<()> {
    let fx = national_firm(&app).await?;
    set_public_level(&fx, Some("2")).await?;
    let shown = preview(&fx).await?;
    assert_eq!(line(&shown, "Cliente é órgão público"), "Estado");
    assert!(shown.client_questions.purchase && shown.can_issue);
    // The reducer lowers the taxes, so more of the fee is service: 6.2712% CBS and 0.0604% IBS, all for the state.
    assert_eq!(split_of(&shown), ["94326", "5620", "54", "100000", "0"]);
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

/// An unknown answer must not go out as "not a public body", whatever the invoice says.
#[laravel::test]
async fn a_company_is_asked_if_it_is_a_public_body_and_a_person_is_not(app: Application) -> laravel::Result<()> {
    let mut fx = national_fixture(&app).await?;
    for marked in [false, true] {
        fx.invoice_id = emit_test_invoice_with_opts(fx.firm.id, fx.admin.id, COMPETENCE, marked).await?;
        db::query!("UPDATE finance_contact_documents SET public_body_level = NULL WHERE firm_id = {fx.firm.id}")
            .update()
            .await?;
        let shown = preview(&fx).await?;
        assert!(shown.client_questions.public_body);
        assert!(shown.blocking_issues.join("\n").contains("E0903"), "{marked}");
    }
    let client_id = client_of(&fx).await?;
    let member_id = crate::common::finance::member_id(fx.firm.id, fx.admin.id).await?;
    let cpf = "52998224725";
    app::services::payments::save_payer_document(fx.firm.id, client_id, "cpf", cpf, member_id, fx.admin.id).await?;
    set_public_level(&fx, None).await?;
    let shown = preview(&fx).await?;
    assert!(!shown.client_questions.public_body);
    assert_eq!(shown.blocking_issues, Vec::<String>::new());
    Ok(())
}

#[laravel::test]
async fn a_state_owned_company_is_not_a_public_body(app: Application) -> laravel::Result<()> {
    let fx = national_firm(&app).await?;
    let shown = preview(&fx).await?;
    assert!(shown.client_questions.public_body && !shown.client_questions.purchase);
    // An answer nobody asked for is left out.
    let xml = issued_xml(&fx, GovernmentPurchase::parse(Some("1"), None)?).await?;
    assert!(!xml.contains("<tpOper>") && !xml.contains("<tpEnteGov>"), "{xml}");
    Ok(())
}

/// The answers belong to the number they were given for.
#[laravel::test]
async fn another_cnpj_starts_without_the_answers_of_the_old_one(app: Application) -> laravel::Result<()> {
    let fx = national_fixture(&app).await?;
    let client_id = client_of(&fx).await?;
    let member_id = crate::common::finance::member_id(fx.firm.id, fx.admin.id).await?;
    let save = async |document: &str| {
        app::services::payments::save_payer_document(fx.firm.id, client_id, "cnpj", document, member_id, fx.admin.id)
            .await
    };
    save(TAKER_CNPJ).await?;
    assert_eq!(issues_of(&fx).await?, "", "the same number keeps its answers");
    save("12ABC34501DE35").await?;
    let issues = issues_of(&fx).await?;
    assert!(
        issues.contains("E0903") && issues.contains("endereço do cliente"),
        "{issues}"
    );
    let details = nfse::export_client_details(fx.firm.id, client_id).await?;
    assert!(details.is_none_or(|d| d.address.is_none() && d.personal_use.is_none() && d.public_body_level.is_none()));
    Ok(())
}

/// A note whose taxes the national system calculated.
fn note_with_taxes(dps_id: &str, cbs: &str, ibs: &str) -> AuthorizedNote {
    let now = laravel::now().timestamp();
    let mut note = FakeNfseProvider::sample_authorized_full(dps_id, "77", TEST_CNPJ, TAKER_CNPJ, SERVICE_CENTS, now);
    let totals = format!(
        "<IBSCBS><totCIBS><vTotNF>1.00</vTotNF><gIBS><vIBSTot>{ibs}</vIBSTot></gIBS><gCBS><vCBS>{cbs}</vCBS></gCBS></totCIBS></IBSCBS><DPS "
    );
    note.xml = note.xml.replacen("<DPS ", &totals, 1);
    note
}

/// The city's own rate may differ from the one ActaZ knows. The note exists, so it stays and the difference is shown.
#[laravel::test]
async fn a_total_that_differs_from_the_fee_is_shown_and_the_note_is_kept(app: Application) -> laravel::Result<()> {
    let mut fx = national_fixture(&app).await?;
    for (cbs, ibs, differing) in [("89.84", "0.86", None), ("92.68", "0.90", Some("100288"))] {
        let fake = FakeNfseProvider::new();
        fake.push_emit(Err(NfseTransportError::Timeout));
        let _guard = nfse::install_test_provider_for_firm(fx.firm.id, std::sync::Arc::new(fake.clone()));
        let confirm = confirm_from_preview(&preview(&fx).await?);
        let sent = nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm, &fake).await?;
        let found = note_with_taxes(&sent.dps_id, cbs, ibs);
        fake.push_query(Ok(QueryDpsOutcome::Found(found)));
        let doc = nfse::reconcile_uncertain(fx.firm.id, fx.invoice_id, &fx.admin).await?;
        assert_eq!(doc.status, "autorizada");
        assert_eq!(doc.differing_total_cents.as_deref(), differing);
        let listed = nfse::latest_documents_by_invoice(fx.firm.id).await?;
        let listed = &listed.get(&fx.invoice_id).or(listed.values().next()).expect("document");
        assert_eq!(listed.differing_total_cents, doc.differing_total_cents);
        fx.invoice_id = emit_test_invoice_with_opts(fx.firm.id, fx.admin.id, COMPETENCE, false).await?;
    }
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

/// No rule about its contents applies to a request that was signed before.
#[laravel::test]
async fn a_request_already_signed_is_sent_again_as_it_was(app: Application) -> laravel::Result<()> {
    let fx = national_firm(&app).await?;
    let fake = FakeNfseProvider::new();
    let _guard = nfse::install_test_provider_for_firm(fx.firm.id, std::sync::Arc::new(fake.clone()));
    let confirm = confirm_from_preview(&preview(&fx).await?);
    fake.push_emit(Err(NfseTransportError::Timeout));
    nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm, &fake).await?;
    fake.push_query(Ok(QueryDpsOutcome::NotFound));
    nfse::reconcile_uncertain(fx.firm.id, fx.invoice_id, &fx.admin).await?;

    db::query!("UPDATE firm_nfse_settings SET approx_source = NULL, approx_federal_bps = NULL, approx_state_bps = NULL, approx_city_bps = NULL, approx_source_date = NULL WHERE firm_id = {fx.firm.id}")
        .update()
        .await?;
    let shown = preview(&fx).await?;
    assert_eq!(shown.blocking_issues, Vec::<String>::new());
    assert!(line(&shown, "Reenvio").contains("mesmo pedido"));
    let confirm = confirm_from_preview(&shown);
    fake.push_emit(Ok(EmitDpsOutcome::Authorized(FakeNfseProvider::sample_authorized(
        &fake.recorded_emits()[0].dps_id,
        "78",
        laravel::now().timestamp(),
    ))));
    let doc = nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm, &fake).await?;
    assert_eq!(doc.status, "autorizada");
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
