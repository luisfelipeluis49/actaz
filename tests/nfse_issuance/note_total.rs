//! The total of an authorized note against the one the preview announced (#459, ADR 0086).

use app::services::nfse::{
    self, AuthorizedNote, FakeNfseProvider, NfseDocumentSummary, NfseTransportError, QueryDpsOutcome,
};
use laravel::db;
use laravel::testing::prelude::*;

use super::fixtures::{COMPETENCE, SERVICE_CENTS, confirm_from_preview, national_fixture, national_settings};
use super::lifecycle_and_http::{NfseFixture, TAKER_CNPJ, TEST_CNPJ, emit_test_invoice_with_opts};

/// A note whose taxes the national system calculated.
fn note_with_taxes(dps_id: &str, service_cents: i64, cbs: &str, ibs: &str) -> AuthorizedNote {
    let now = laravel::now().timestamp();
    let mut note = FakeNfseProvider::sample_authorized_full(dps_id, "77", TEST_CNPJ, TAKER_CNPJ, service_cents, now);
    let totals = format!(
        "<IBSCBS><totCIBS><vTotNF>1.00</vTotNF><gIBS><vIBSTot>{ibs}</vIBSTot></gIBS><gCBS><vCBS>{cbs}</vCBS></gCBS></totCIBS></IBSCBS><DPS "
    );
    note.xml = note.xml.replacen("<DPS ", &totals, 1);
    note
}

/// Issues the note of the invoice; the authority answers with this service value and these taxes.
async fn issued(fx: &NfseFixture, service_cents: i64, cbs: &str, ibs: &str) -> laravel::Result<NfseDocumentSummary> {
    let fake = FakeNfseProvider::new();
    fake.push_emit(Err(NfseTransportError::Timeout));
    let _guard = nfse::install_test_provider_for_firm(fx.firm.id, std::sync::Arc::new(fake.clone()));
    let confirm = confirm_from_preview(&nfse::preview_for_invoice(fx.firm.id, fx.invoice_id).await?);
    let sent = nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm, &fake).await?;
    let found = note_with_taxes(&sent.dps_id, service_cents, cbs, ibs);
    fake.push_query(Ok(QueryDpsOutcome::Found(found)));
    let doc = nfse::reconcile_uncertain(fx.firm.id, fx.invoice_id, &fx.admin).await?;
    assert_eq!(doc.status, "autorizada");
    assert_eq!(listed_difference(fx).await?, doc.differing_total_cents);
    Ok(doc)
}

/// What the invoice page shows.
async fn listed_difference(fx: &NfseFixture) -> laravel::Result<Option<String>> {
    let documents = nfse::latest_documents_by_invoice(fx.firm.id).await?;
    Ok(documents[&fx.invoice_id].differing_total_cents.clone())
}

/// The city's own rate may differ from the one ActaZ knows. The note exists, so it stays and the difference is shown.
#[laravel::test]
async fn a_total_that_was_not_announced_is_shown_while_the_note_is_valid(app: Application) -> laravel::Result<()> {
    let mut fx = national_fixture(&app).await?;
    let equal = issued(&fx, SERVICE_CENTS, "89.84", "0.86").await?;
    assert_eq!(equal.differing_total_cents, None);
    fx.invoice_id = emit_test_invoice_with_opts(fx.firm.id, fx.admin.id, COMPETENCE, false).await?;
    let differs = issued(&fx, SERVICE_CENTS, "92.68", "0.90").await?;
    assert_eq!(differs.differing_total_cents.as_deref(), Some("100288"));

    db::query!("UPDATE nfse_documents SET status = 'cancelada' WHERE id = {differs.id}")
        .update()
        .await?;
    assert_eq!(listed_difference(&fx).await?, None);
    Ok(())
}

/// At 3% of ISS no service value gives R$ 1.000,00: the preview announces R$ 999,99, and the note has that total.
#[laravel::test]
async fn an_announced_missing_cent_is_no_difference(app: Application) -> laravel::Result<()> {
    let fx = national_fixture(&app).await?;
    let mut settings = national_settings();
    settings.iss_rate_bps = Some(300);
    nfse::save_settings(&fx.firm, &fx.admin, settings).await?;
    let shown = nfse::preview_for_invoice(fx.firm.id, fx.invoice_id).await?;
    let split = shown.fee_split.expect("split");
    assert_eq!(
        (split.total_cents.as_str(), split.shortfall_cents.as_str()),
        ("99999", "1")
    );

    let doc = issued(&fx, 90_756, "91.55", "0.88").await?;
    assert_eq!(doc.differing_total_cents, None);
    Ok(())
}
