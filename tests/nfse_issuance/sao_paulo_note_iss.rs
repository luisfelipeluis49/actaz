//! The ISS that the city calculated beside the one of ActaZ, and the city's error texts (#459, ADR 0086).

use app::services::nfse;
use laravel::db;
use laravel::testing::prelude::*;

use super::sao_paulo_city::{Note, event, found, lot_accepted, lot_reply, not_found};
use super::sao_paulo_flow::{city, city_firm, issue};

/// R$ 1.000,00 with everything included: ActaZ takes 5% of R$ 934,73, and a city that takes 5% of the whole fee gets
/// R$ 50,00. The note is valid either way.
#[laravel::test]
async fn another_iss_is_shown_and_never_blocks_the_note(app: Application) -> laravel::Result<()> {
    for (iss, expected) in [("46.74", None), ("50.00", Some("5000")), ("53.68", Some("5368"))] {
        let fx = city_firm(&app, "producao").await?;
        let note = Note { iss, ..Note::default() };
        let (_pfx, city) = city(vec![not_found(), lot_accepted(1, 321), found(&[note])]).await;
        let provider = city.released();
        let _guard = nfse::install_test_provider_for_firm(fx.firm.id, std::sync::Arc::new(provider.clone()));
        let doc = issue(&fx, &provider).await?;
        assert_eq!((doc.status.as_str(), doc.rejection_code), ("autorizada", None));
        assert_eq!(doc.announced_iss_cents.as_deref(), Some("4674"));
        assert_eq!(doc.differing_iss_cents.as_deref(), expected);
        let listed = nfse::latest_documents_by_invoice(fx.firm.id).await?;
        assert_eq!(listed[&fx.invoice_id].differing_iss_cents.as_deref(), expected);

        db::query!("UPDATE nfse_documents SET status = 'cancelada' WHERE id = {doc.id}")
            .update()
            .await?;
        let listed = nfse::latest_documents_by_invoice(fx.firm.id).await?;
        assert_eq!(listed[&fx.invoice_id].differing_iss_cents, None);
    }
    Ok(())
}

#[laravel::test]
async fn an_error_text_of_the_city_is_stored_without_tax_ids(app: Application) -> laravel::Result<()> {
    let fx = city_firm(&app, "homologacao").await?;
    let text = "CNPJ 11.222.333/0001-81 não autorizado, tomador 12345678909";
    let (_pfx, city) = city(vec![lot_reply(false, &event("Erro", "1206", text))]).await;
    let doc = issue(&fx, &city.unreleased()).await?;
    assert_eq!(doc.status, "rejeitada");
    assert_eq!(
        doc.rejection_message.as_deref(),
        Some("CNPJ [CNPJ oculto] não autorizado, tomador [CPF oculto]")
    );
    Ok(())
}
