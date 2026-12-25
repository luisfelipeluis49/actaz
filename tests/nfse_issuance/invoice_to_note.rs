//! One fee, taxed once: the invoice, its preview, the note and the printed note ask the client for the same payment
//! (#473, ADR 0086).

use app::models::{Contact, LegalCase};
use app::services::nfse::{self, AuthorizedNote, FakeNfseProvider, NfsePreview, NfseTransportError, QueryDpsOutcome};
use app::services::pdf::{self, FakePdfRenderer};
use app::services::{invoicing, payments, timesheets};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;

use crate::common::finance;

use super::fixtures::{
    COMPETENCE, confirm_from_preview, national_fixture, national_settings, set_iss, start_rules_on, travel,
};
use super::lifecycle_and_http::{NfseFixture, TAKER_CNPJ, TEST_CNPJ, day_of};
use super::routing_and_xsd::assert_valid_xsd;
use super::sao_paulo_city::city_client;

const DPS_XSD: &str = "tests/fixtures/nfse/xsd/1.02/DPS_v1.02.xsd";

/// What the national system calculates for a service value, as the printed note shows it.
pub(super) struct Calculated {
    pub(super) iss: &'static str,
    pub(super) cbs: &'static str,
    pub(super) ibs: &'static str,
}

struct Case {
    fee_cents: i64,
    /// IRRF, CSLL and ISS withheld, and what the client pays.
    invoice: (i64, i64, i64, i64),
    in_note: &'static [&'static str],
    not_in_note: &'static [&'static str],
    calculated: Calculated,
    printed: &'static [&'static str],
}

/// 5% of ISS and the reduction of 30%.
const CASES: [Case; 2] = [
    Case {
        fee_cents: 100_000,
        // 1% of R$ 1.000,00 is R$ 10,00, which is still waived.
        invoice: (1_500, 0, 4_674, 93_826),
        in_note: &["<vServ>934.73</vServ>", "<tribFed><vRetIRRF>15.00</vRetIRRF></tribFed>"],
        not_in_note: &["piscofins", "vRetCSLL"],
        calculated: Calculated {
            iss: "46.74",
            cbs: "64.65",
            ibs: "0.62",
        },
        printed: &["934,73", "64,65", "0,62", "1.000,00", "46,74", "15,00", "938,26"],
    },
    Case {
        fee_cents: 1_000_000,
        invoice: (15_000, 10_000, 46_737, 928_263),
        in_note: &[
            "<vServ>9347.32</vServ>",
            "<tribFed><piscofins><CST>00</CST><tpRetPisCofins>8</tpRetPisCofins></piscofins>\
             <vRetIRRF>150.00</vRetIRRF><vRetCSLL>100.00</vRetCSLL></tribFed>",
        ],
        not_in_note: &["vPis", "vCofins"],
        calculated: Calculated {
            iss: "467.37",
            cbs: "646.46",
            ibs: "6.22",
        },
        printed: &[
            "9.347,32",
            "646,46",
            "6,22",
            "10.000,00",
            "467,37",
            "150,00",
            "100,00",
            "9.282,63",
        ],
    },
];

/// A company that answered every question of the note, and a draft invoice for it.
pub(super) async fn company_draft(fx: &NfseFixture, fee_cents: i64, competence: &str) -> laravel::Result<i64> {
    company_draft_with_regime(fx, fee_cents, competence, Some(false)).await
}

async fn company_draft_with_regime(
    fx: &NfseFixture,
    fee_cents: i64,
    competence: &str,
    is_simples: Option<bool>,
) -> laravel::Result<i64> {
    let (firm_id, admin_id) = (fx.firm.id, fx.admin.id);
    let client = create!(Contact::factory() {
        firm_id: firm_id,
        contact_type: "client",
        status: "active",
        name: "Empresa Tomadora Ltda",
        is_company: true,
        is_simples_nacional: is_simples,
    })
    .await?;
    let case = create!(LegalCase::factory() {
        firm_id: firm_id,
        contact_id: Some(client.id),
        responsible_user_id: Some(admin_id),
    })
    .await?;
    let member_id = finance::member_id(firm_id, admin_id).await?;
    payments::save_payer_document(firm_id, client.id, "cnpj", TAKER_CNPJ, member_id, admin_id).await?;
    let mut answers = city_client();
    answers.public_body_level = Some("0".to_owned());
    nfse::save_client_details(firm_id, client.id, admin_id, answers).await?;
    let (worked_on, description) = (day_of(competence, 4), timesheets::encrypt_description("Honorarios")?);
    let entry = db::query!(
        "INSERT INTO time_entries (firm_id,membership_id,legal_case_id,worked_on,minutes,description,billable,status,rate_cents_snapshot,band_code_snapshot)
         VALUES ({firm_id},{member_id},{case.id},{worked_on}::text::date,60,{description},true,'aprovado',{fee_cents},'associado_pleno') RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .expect("entry");
    invoicing::create_draft(firm_id, client.id, &[entry], competence, false, None, None, admin_id).await
}

pub(super) async fn emit(fx: &NfseFixture, draft: i64, issued_on: &str) -> laravel::Result<String> {
    let category = finance::category(fx.firm.id, "honorarios_contratuais").await?;
    invoicing::emit(fx.firm.id, draft, category, "2027-12-30", issued_on, fx.admin.id).await
}

/// The firm withholds ISS at 5% and confirmed the reduction.
async fn ordinary_firm(app: &Application) -> laravel::Result<NfseFixture> {
    let fx = national_fixture(app).await?;
    set_iss(fx.firm.id, Some(500), true).await?;
    let mut settings = national_settings();
    settings.ibscbs_cst = Some("200".to_owned());
    settings.ibscbs_c_class_trib = Some("200052".to_owned());
    settings.tax_rules.confirm_ibscbs_reduction = true;
    nfse::save_settings(&fx.firm, &fx.admin, settings).await?;
    Ok(fx)
}

async fn stored_amounts(invoice_id: i64) -> laravel::Result<(i64, i64, i64, i64)> {
    Ok(
        db::query!("SELECT irrf_cents, csll_cents, iss_cents, net_cents FROM invoices WHERE id = {invoice_id}")
            .select_one_as()
            .await?
            .expect("invoice"),
    )
}

#[laravel::test]
async fn an_ordinary_invoice_to_a_company_becomes_a_note_that_asks_for_the_same_payment(
    app: Application,
) -> laravel::Result<()> {
    let mut fx = ordinary_firm(&app).await?;
    for case in CASES {
        fx.invoice_id = company_draft(&fx, case.fee_cents, COMPETENCE).await?;
        let draft = invoicing::preview_withholding(fx.firm.id, fx.invoice_id)
            .await?
            .expect("draft");
        assert_eq!(draft.net_cents, Some(case.invoice.3.to_string()));
        emit(&fx, fx.invoice_id, "2027-03-05").await?;
        assert_eq!(stored_amounts(fx.invoice_id).await?, case.invoice);

        let shown = nfse::preview_for_invoice(fx.firm.id, fx.invoice_id).await?;
        assert_eq!(shown.blocking_issues, Vec::<String>::new());
        assert_eq!(shown.amounts.net_cents, case.invoice.3.to_string());
        let request = issue_and_find(&fx, &shown, &case.calculated).await?;
        assert_valid_xsd(DPS_XSD, &request);
        for part in case.in_note {
            assert!(request.contains(part), "{part}\n{request}");
        }
        for absent in case.not_in_note {
            assert!(!request.contains(absent), "{absent}\n{request}");
        }
        assert_printed(&fx, case.printed).await?;
    }
    Ok(())
}

/// Sends the note, whose answer gets lost, and finds it with the values the national system calculated. Returns the
/// request.
pub(super) async fn issue_and_find(
    fx: &NfseFixture,
    shown: &NfsePreview,
    taxes: &Calculated,
) -> laravel::Result<String> {
    let fake = FakeNfseProvider::new();
    fake.push_emit(Err(NfseTransportError::Timeout));
    let _guard = nfse::install_test_provider_for_firm(fx.firm.id, std::sync::Arc::new(fake.clone()));
    let confirm = confirm_from_preview(shown);
    nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm, &fake).await?;
    let sent = fake.recorded_emits().remove(0);
    fake.push_query(Ok(QueryDpsOutcome::Found(authorized(
        &sent.dps_id,
        &sent.signed_xml,
        taxes,
    ))));
    let doc = nfse::reconcile_uncertain(fx.firm.id, fx.invoice_id, &fx.admin).await?;
    assert_eq!((doc.status.as_str(), doc.differing_total_cents), ("autorizada", None));
    Ok(sent.signed_xml)
}

/// An authorized note is the request inside what the national system calculated.
fn authorized(dps_id: &str, request: &str, taxes: &Calculated) -> AuthorizedNote {
    let now = laravel::now().timestamp();
    let mut note = FakeNfseProvider::sample_authorized_full(dps_id, "77", TEST_CNPJ, TAKER_CNPJ, 1, now);
    let element = |xml: &str| {
        let (start, end) = (xml.find("<DPS").expect("DPS"), xml.rfind("</DPS>").expect("DPS end"));
        xml[start..end + "</DPS>".len()].to_owned()
    };
    let Calculated { iss, cbs, ibs } = taxes;
    let calculated = format!(
        "<valores><vISSQN>{iss}</vISSQN></valores><IBSCBS><totCIBS><gIBS><vIBSTot>{ibs}</vIBSTot></gIBS>\
         <gCBS><vCBS>{cbs}</vCBS></gCBS></totCIBS></IBSCBS>{}",
        element(request)
    );
    note.xml = note.xml.replacen(&element(&note.xml), &calculated, 1);
    note
}

pub(super) async fn assert_printed(fx: &NfseFixture, amounts: &[&str]) -> laravel::Result<()> {
    let renderer = FakePdfRenderer::new();
    let printable = nfse::printable_document_for_invoice(fx.firm.id, fx.invoice_id).await?;
    pdf::render(&*renderer, printable).await?;
    let html = &renderer.pages()[0].html;
    for amount in amounts {
        assert!(html.contains(amount), "{amount}: {html}");
    }
    Ok(())
}

/// Before the start the client still withholds 4.65%, which ActaZ does not calculate: it says so and never shows zero.
#[laravel::test]
async fn an_invoice_before_the_start_says_what_it_does_not_calculate(app: Application) -> laravel::Result<()> {
    let mut fx = ordinary_firm(&app).await?;
    travel(&app, "2027-02-10T15:00:00Z")?;
    fx.invoice_id = company_draft(&fx, 1_000_000, "2027-02-01").await?;
    let draft = invoicing::preview_withholding(fx.firm.id, fx.invoice_id)
        .await?
        .expect("draft");
    assert_eq!(
        (draft.csll_cents, draft.contributions_from.as_deref()),
        (None, Some(COMPETENCE))
    );
    emit(&fx, fx.invoice_id, "2027-02-10").await?;
    // ISS is on the full fee, because CBS and IBS are not in it yet.
    assert_eq!(stored_amounts(fx.invoice_id).await?, (15_000, 0, 50_000, 935_000));
    let row = invoicing::invoices(fx.firm.id)
        .await?
        .into_iter()
        .find(|row| row.id == fx.invoice_id);
    assert_eq!(row.expect("row").csll_cents, None);

    travel(&app, "2027-03-05T15:00:00Z")?;
    let note = nfse::preview_for_invoice(fx.firm.id, fx.invoice_id).await?;
    assert!(!note.amounts.contributions_calculated);
    let issues = note.blocking_issues.join("\n");
    assert!(
        issues.contains("sem o cálculo da retenção de PIS, COFINS e CSLL"),
        "{issues}"
    );
    Ok(())
}

/// A note has a field for each tax, and a typed amount does not say which tax it is. A typed zero is refused too: the
/// note would state the calculated taxes that it replaced as zero.
#[laravel::test]
async fn a_typed_amount_never_reaches_a_note(app: Application) -> laravel::Result<()> {
    let mut fx = ordinary_firm(&app).await?;
    // R$ 479,80 of ISS is withheld as well: the CBS and IBS of a sale to a public body are lower.
    for (typed, net) in [("945,00", "857520"), ("0", "952020")] {
        fx.invoice_id = company_draft(&fx, 1_000_000, COMPETENCE).await?;
        db::query!("UPDATE invoices SET public_body_payer = true WHERE id = {fx.invoice_id}")
            .update()
            .await?;
        invoicing::set_typed_withholding(fx.firm.id, fx.invoice_id, Some(typed), None, fx.admin.id).await?;
        emit(&fx, fx.invoice_id, "2027-03-05").await?;

        let shown = nfse::preview_for_invoice(fx.firm.id, fx.invoice_id).await?;
        let expected = "retidos digitado à mão, e a NFS-e emitida pelo ActaZ só leva o que ele calculou";
        assert!(
            shown.blocking_issues[0].contains(expected),
            "{:?}",
            shown.blocking_issues
        );
        assert!(!shown.can_issue && !shown.blocking_issues.join("").contains("foi emitida antes de"));
        assert_eq!(shown.amounts.net_cents, net);

        let fake = FakeNfseProvider::new();
        let confirm = confirm_from_preview(&shown);
        let refused = nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm, &fake).await;
        let refused = format!("{:?}", refused.expect_err("refused"));
        assert!(refused.contains(expected), "{refused}");
        assert!(fake.recorded_emits().is_empty());
        let (firm, admin) = (fx.firm.id, fx.admin.id);
        invoicing::update_nsfe(firm, fx.invoice_id, Some("123"), Some("2027-03-06"), None, admin).await?;
    }
    Ok(())
}

/// The plenary of the Supreme Court may still change the day, so everything has to follow the one value.
#[laravel::test]
async fn moving_the_start_date_moves_the_invoice_the_note_and_the_texts(app: Application) -> laravel::Result<()> {
    let mut fx = ordinary_firm(&app).await?;
    start_rules_on(&app, "2027-05-01").await;
    fx.invoice_id = company_draft(&fx, 1_000_000, COMPETENCE).await?;
    let draft = invoicing::preview_withholding(fx.firm.id, fx.invoice_id)
        .await?
        .expect("draft");
    assert_eq!(draft.contributions_from.as_deref(), Some("2027-05-01"));
    emit(&fx, fx.invoice_id, "2027-03-05").await?;
    assert_eq!(stored_amounts(fx.invoice_id).await?, (15_000, 0, 50_000, 935_000));
    let issues = nfse::preview_for_invoice(fx.firm.id, fx.invoice_id)
        .await?
        .blocking_issues
        .join("\n");
    assert!(
        issues.contains("a partir de 01/05/2027") && !issues.contains("01/03/2027"),
        "{issues}"
    );

    start_rules_on(&app, "2027-01-01").await;
    travel(&app, "2027-01-05T15:00:00Z")?;
    fx.invoice_id = company_draft(&fx, 1_000_000, "2027-01-01").await?;
    emit(&fx, fx.invoice_id, "2027-01-05").await?;
    assert_eq!(stored_amounts(fx.invoice_id).await?, (15_000, 10_000, 46_737, 928_263));
    let shown = nfse::preview_for_invoice(fx.firm.id, fx.invoice_id).await?;
    assert_eq!(shown.blocking_issues, Vec::<String>::new());
    Ok(())
}

/// The example beside a fee looks at the first month of the rules, whose year may have no rates yet.
#[laravel::test]
async fn the_fee_warning_follows_the_start_date(app: Application) -> laravel::Result<()> {
    let fx = ordinary_firm(&app).await?;
    travel(&app, "2026-12-23T15:00:00Z")?;
    assert!(nfse::fee_tax_notice(fx.firm.id).await?.is_some());
    start_rules_on(&app, "2028-01-01").await;
    assert_eq!(nfse::fee_tax_notice(fx.firm.id).await?, None);
    Ok(())
}

/// ActaZ asks, and never falls back to the full fee.
#[laravel::test]
async fn withheld_iss_waits_for_the_answers_that_decide_it(app: Application) -> laravel::Result<()> {
    let fx = ordinary_firm(&app).await?;
    let draft = company_draft(&fx, 1_000_000, COMPETENCE).await?;
    set_iss(fx.firm.id, None, true).await?;
    assert_waits(&fx, draft, "Configuração de ISS").await?;
    set_iss(fx.firm.id, Some(500), true).await?;
    db::query!(
        "UPDATE firm_nfse_settings SET ibscbs_cst = NULL, ibscbs_c_class_trib = NULL WHERE firm_id = {fx.firm.id}"
    )
    .update()
    .await?;
    assert_waits(&fx, draft, "CST e o cClassTrib").await?;
    // Nobody withholds ISS, so nothing has to be answered.
    set_iss(fx.firm.id, None, false).await?;
    emit(&fx, draft, "2027-03-05").await?;
    assert_eq!(stored_amounts(draft).await?, (15_000, 10_000, 0, 975_000));
    Ok(())
}

async fn assert_waits(fx: &NfseFixture, draft: i64, expected: &str) -> laravel::Result<()> {
    let preview = invoicing::preview_withholding(fx.firm.id, draft).await?.expect("draft");
    let missing = preview.missing_answer.expect("missing answer");
    assert!(missing.contains(expected), "{missing}");
    assert_eq!((preview.iss_cents, preview.net_cents), (None, None));
    let refused = emit(fx, draft, "2027-03-05").await.expect_err("refused");
    assert_eq!(refused.status(), 422);
    let status = db::query!("SELECT status FROM invoices WHERE id = {draft}")
        .scalar::<String>()
        .await?;
    assert_eq!(status.as_deref(), Some("rascunho"));
    Ok(())
}

/// IN RFB 2.356/2026 art. 27: Simples Nacional client company is exempt from IRRF and CSLL (ISS untouched).
/// R$ 10,000.00 / ISS 5% / 30% reduction -> net R$ 9,532.63 across invoice, receivable, NFS-e XML, and DANFSe.
#[laravel::test]
async fn a_simples_nacional_client_is_blocked_until_answered_then_zeroes_irrf_and_csll(
    app: Application,
) -> laravel::Result<()> {
    let mut fx = ordinary_firm(&app).await?;
    fx.invoice_id = company_draft_with_regime(&fx, 1_000_000, COMPETENCE, None).await?;
    assert_waits(&fx, fx.invoice_id, "Simples Nacional").await?;
    answer_client_simples_via_route(&app, &fx, true).await?;
    emit(&fx, fx.invoice_id, "2027-03-05").await?;
    assert_eq!(stored_amounts(fx.invoice_id).await?, (0, 0, 46_737, 953_263));
    assert_eq!(fee_title_amount(fx.invoice_id).await?, Some(953_263));

    let shown = nfse::preview_for_invoice(fx.firm.id, fx.invoice_id).await?;
    assert_eq!(shown.blocking_issues, Vec::<String>::new());
    assert_eq!(shown.amounts.net_cents, "953263");
    let taxes = Calculated {
        iss: "467.37",
        cbs: "646.46",
        ibs: "6.22",
    };
    let request = issue_and_find(&fx, &shown, &taxes).await?;
    assert_valid_xsd(DPS_XSD, &request);
    assert!(
        request.contains("<vServ>9347.32</vServ>") && !request.contains("<tribFed>"),
        "{request}"
    );
    assert_printed(&fx, &["9.347,32", "467,37", "9.532,63"]).await
}

async fn answer_client_simples_via_route(app: &Application, fx: &NfseFixture, value: bool) -> laravel::Result<()> {
    let client_id = db::query!("SELECT client_contact_id FROM invoices WHERE id = {fx.invoice_id}")
        .scalar::<i64>()
        .await?
        .expect("client");
    app.patch(format!("/erp/financeiro/faturamento/clientes/{client_id}/simples"))
        .acting_as(&fx.admin)
        .json(serde_json::json!({ "is_simples_nacional": value }))
        .await
        .assert_redirect();
    Ok(())
}

async fn fee_title_amount(invoice_id: i64) -> laravel::Result<Option<i64>> {
    db::query!(
        "SELECT t.amount_cents FROM finance_titles t JOIN invoices i ON i.receivable_title_id = t.id WHERE i.id = {invoice_id}"
    )
    .scalar::<i64>()
    .await
}

/// R$ 123,456.78 at 5% ISS without 30% reduction: no integer-cent `vServ` reaches the exact fee (1 cent shortfall).
/// Invoice net is R$ 114,757.41; printed DANFSe keeps XML payable R$ 114,757.40 and prints the rounding note.
#[laravel::test]
async fn rounding_shortfall_of_one_cent_is_noted_on_printed_danfse(app: Application) -> laravel::Result<()> {
    let mut fx = national_fixture(&app).await?;
    set_iss(fx.firm.id, Some(500), true).await?;
    fx.invoice_id = company_draft(&fx, 12_345_678, COMPETENCE).await?;
    emit(&fx, fx.invoice_id, "2027-03-05").await?;
    let (irrf, csll, iss, net) = stored_amounts(fx.invoice_id).await?;
    assert_eq!((irrf, csll, iss, net), (185_185, 123_457, 561_295, 11_475_741));

    let shown = nfse::preview_for_invoice(fx.firm.id, fx.invoice_id).await?;
    let split = shown.fee_split.as_ref().expect("split");
    assert_eq!(split.shortfall_cents, "1");
    let taxes = Calculated {
        iss: "5612.95",
        cbs: "11091.18",
        ibs: "106.64",
    };
    let _ = issue_and_find(&fx, &shown, &taxes).await?;
    assert_printed(
        &fx,
        &[
            "114.757,40",
            "Diferença de arredondamento de R$ 0,01 em relação à fatura (valor líquido a pagar na fatura: R$ 114.757,41).",
        ],
    )
    .await
}

/// Public-body level on the client activates `public_body_payer` in the NFS-e preview even when the draft box was unchecked.
#[laravel::test]
async fn public_body_level_sets_warning_in_nfse_preview(app: Application) -> laravel::Result<()> {
    let mut fx = ordinary_firm(&app).await?;
    fx.invoice_id = company_draft(&fx, 1_000_000, COMPETENCE).await?;
    let client_id = db::query!("SELECT client_contact_id FROM invoices WHERE id = {fx.invoice_id}")
        .scalar::<i64>()
        .await?
        .expect("client");
    emit(&fx, fx.invoice_id, "2027-03-05").await?;
    let mut details = city_client();
    details.public_body_level = Some("1".to_owned());
    nfse::save_client_details(fx.firm.id, client_id, fx.admin.id, details).await?;
    let shown = nfse::preview_for_invoice(fx.firm.id, fx.invoice_id).await?;
    assert!(shown.public_body_payer && shown.withholding_notes.is_empty());
    let issues = shown.blocking_issues.join("\n");
    assert!(issues.contains("cancele a fatura e emita outra"), "{issues}");
    Ok(())
}
