//! The note of an invoice paid by a public body or by a company of the Union (#479, ADR 0039, ADR 0086).

use app::services::nfse::{self, GovernmentPurchase};
use app::services::payments;
use laravel::db;
use laravel::testing::prelude::*;

use super::fixtures::{COMPETENCE, confirm_from_preview, national_fixture};
use super::invoice_to_note::{Calculated, assert_printed, company_draft, emit, issue_and_find};
use super::lifecycle_and_http::NfseFixture;
use super::sao_paulo_city::city_client;
use super::sao_paulo_flow::client_of;
use crate::common::finance::member_id;

/// Fee of R$ 10,000.00 at 5% of ISS, which the client does not withhold, and the full rates of 2027.
async fn invoice_paid_by(fx: &mut NfseFixture, payer: &str, agreement: Option<bool>) -> laravel::Result<()> {
    fx.invoice_id = company_draft(fx, 1_000_000, COMPETENCE).await?;
    say_who_pays(fx, payer, agreement).await?;
    emit(fx, fx.invoice_id, "2027-03-05").await?;
    Ok(())
}

async fn say_who_pays(fx: &NfseFixture, payer: &str, agreement: Option<bool>) -> laravel::Result<()> {
    let mut details = city_client();
    details.set_payer(Some(payer), agreement)?;
    nfse::save_client_details(fx.firm.id, client_of(fx).await?, fx.admin.id, details).await
}

async fn issues(fx: &NfseFixture) -> laravel::Result<String> {
    let shown = nfse::preview_for_invoice(fx.firm.id, fx.invoice_id).await?;
    Ok(shown.blocking_issues.join("\n"))
}

/// The invoice, the request and the printed note have the same cents. For the note such a company is no government.
#[laravel::test]
async fn a_company_of_the_union_withholds_on_the_note_and_is_no_government(app: Application) -> laravel::Result<()> {
    let mut fx = national_fixture(&app).await?;
    invoice_paid_by(&mut fx, "estatal_federal", None).await?;
    let shown = nfse::preview_for_invoice(fx.firm.id, fx.invoice_id).await?;
    assert_eq!(shown.blocking_issues, Vec::<String>::new());
    assert!(!shown.public_body_payer && !shown.client_questions.purchase);
    assert_eq!(
        (shown.amounts.net_cents.as_str(), shown.amounts.irrf_rate_bps),
        ("942000", 480)
    );
    assert!(shown.withholding_notes[0].contains("Empresa estatal federal"));
    let split = shown.fee_split.as_ref().expect("split");
    let decimal = |cents: &str| format!("{}.{:0>2}", &cents[..cents.len().max(3) - 2], &cents[cents.len() - 2..]);
    let (cbs, ibs) = (decimal(&split.cbs_cents), decimal(&split.ibs_cents));
    let (cbs, ibs): (&'static str, &'static str) = (cbs.leak(), ibs.leak());
    let request = issue_and_find(&fx, &shown, &Calculated { iss: "0.00", cbs, ibs }).await?;
    assert!(
        request.contains("<vRetIRRF>480.00</vRetIRRF><vRetCSLL>100.00</vRetCSLL>"),
        "{request}"
    );
    assert!(
        !request.contains("tpEnteGov") && !request.contains("tpOper"),
        "{request}"
    );
    assert_printed(&fx, &["480,00", "100,00", "9.420,00"]).await
}

/// A state without the agreement: IRRF only, and the note still names the government.
#[laravel::test]
async fn a_state_withholds_only_the_irrf_on_the_note(app: Application) -> laravel::Result<()> {
    let mut fx = national_fixture(&app).await?;
    invoice_paid_by(&mut fx, "2", Some(false)).await?;
    let shown = nfse::preview_for_invoice(fx.firm.id, fx.invoice_id).await?;
    assert_eq!(shown.blocking_issues, Vec::<String>::new());
    let fake = nfse::FakeNfseProvider::new();
    let mut confirm = confirm_from_preview(&shown);
    confirm.purchase = GovernmentPurchase::parse(Some("1"), None)?;
    nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm, &fake).await?;
    let request = fake.recorded_emits().remove(0).signed_xml;
    assert!(
        request.contains("<tribFed><vRetIRRF>480.00</vRetIRRF></tribFed>"),
        "{request}"
    );
    assert!(request.contains("<tpEnteGov>2</tpEnteGov>"), "{request}");
    Ok(())
}

/// The answers changed after the invoice: a note with the old amounts would contradict them.
#[laravel::test]
async fn a_note_with_other_amounts_than_todays_answers_is_refused(app: Application) -> laravel::Result<()> {
    let mut fx = national_fixture(&app).await?;
    invoice_paid_by(&mut fx, "0", None).await?;
    assert_eq!(issues(&fx).await?, "");
    for (payer, agreement) in [("estatal_federal", None), ("1", None), ("4", Some(false)), ("4", None)] {
        say_who_pays(&fx, payer, agreement).await?;
        let text = issues(&fx).await?;
        assert!(
            text.contains("a fatura reteve R$ 150,00 de IRRF") && text.contains("retém R$ 480,00"),
            "{payer}: {text}"
        );
    }
    say_who_pays(&fx, "0", None).await?;
    assert_eq!(issues(&fx).await?, "");

    // The other way round, and with an answer that gives the same amounts.
    invoice_paid_by(&mut fx, "1", None).await?;
    say_who_pays(&fx, "4", Some(true)).await?;
    assert_eq!(issues(&fx).await?, "", "4.8% and 1% as well");
    say_who_pays(&fx, "0", None).await?;
    assert!(issues(&fx).await?.contains("retém R$ 150,00 e R$ 100,00"));

    let (client, member) = (client_of(&fx).await?, member_id(fx.firm.id, fx.admin.id).await?);
    payments::save_payer_document(fx.firm.id, client, "cpf", "52998224725", member, fx.admin.id).await?;
    let text = issues(&fx).await?;
    assert!(text.contains("o cliente agora tem um CPF"), "{text}");
    Ok(())
}

/// The preview is confirmed with its answers: another one in the meantime asks for a new preview.
#[laravel::test]
async fn an_answer_that_changes_after_the_preview_stops_the_note(app: Application) -> laravel::Result<()> {
    let mut fx = national_fixture(&app).await?;
    invoice_paid_by(&mut fx, "estatal_federal", None).await?;
    let shown = nfse::preview_for_invoice(fx.firm.id, fx.invoice_id).await?;
    say_who_pays(&fx, "0", None).await?;
    let fake = nfse::FakeNfseProvider::new();
    let confirm = confirm_from_preview(&shown);
    let refused = nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm, &fake).await;
    assert!(refused.is_err() && fake.recorded_emits().is_empty());
    let documents = db::query!("SELECT count(*) FROM nfse_documents WHERE invoice_id={fx.invoice_id}")
        .scalar::<i64>()
        .await?;
    assert_eq!(documents, Some(0));
    Ok(())
}
