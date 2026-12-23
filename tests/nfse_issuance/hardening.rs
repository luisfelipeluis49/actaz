//! Hardening tests for NFS-e Blockers B1–B5 and concurrent double-click protection (#439, ADR 0086).

use std::sync::Arc;

use app::services::invoicing;
use app::services::nfse::{
    self, EmitDpsOutcome, FakeNfseProvider, NfseTransportError, QueryDpsOutcome, install_test_provider_for_firm,
};
use laravel::db;
use laravel::testing::prelude::*;

use super::fixtures::{national_fixture, national_settings};
use super::lifecycle_and_http::{TAKER_CNPJ, TEST_CNPJ, current_confirmation};

async fn enable_production(firm: &app::models::Firm, admin: &app::models::User) -> laravel::Result<()> {
    let mut prod = national_settings();
    prod.environment = "producao".to_owned();
    prod.confirm_production = true;
    nfse::save_settings(firm, admin, prod).await?;
    Ok(())
}

#[laravel::test]
async fn e0014_on_resend_transitions_to_incerta_and_recovers_single_note(app: Application) -> laravel::Result<()> {
    let fx = national_fixture(&app).await?;
    enable_production(&fx.firm, &fx.admin).await?;
    let fake = FakeNfseProvider::new();
    let _guard = install_test_provider_for_firm(fx.firm.id, Arc::new(fake.clone()));
    let confirm = current_confirmation(fx.firm.id, fx.invoice_id).await?;

    // First POST times out, 404 lookup puts row in `nao_localizada`
    fake.push_emit(Err(NfseTransportError::Timeout));
    let incerta = nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm, &fake).await?;
    fake.push_query(Ok(QueryDpsOutcome::NotFound));
    let nf = nfse::reconcile_uncertain(fx.firm.id, fx.invoice_id, &fx.admin).await?;
    assert_eq!(nf.status, "nao_localizada");

    // Resend sends EXACT stored XML; authority returns E0014 (duplicate) -> goes to `incerta`, NOT new number!
    fake.push_emit(Ok(EmitDpsOutcome::Rejected {
        code: "E0014".to_owned(),
        message: "DPS ja informada".to_owned(),
    }));
    let dup = nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm, &fake).await?;
    assert_eq!(dup.status, "incerta");
    assert_eq!(dup.rejection_code.as_deref(), Some("NOTA_LOCALIZADA"));
    assert_eq!(dup.dps_id, incerta.dps_id);

    let recovered = FakeNfseProvider::sample_authorized(&dup.dps_id, "20260099", laravel::now().timestamp());
    fake.push_query(Ok(QueryDpsOutcome::Found(recovered)));
    let final_doc = nfse::reconcile_uncertain(fx.firm.id, fx.invoice_id, &fx.admin).await?;
    assert_eq!(final_doc.status, "autorizada");
    let count = db::query!("SELECT COUNT(*) FROM nfse_documents WHERE invoice_id = {fx.invoice_id}")
        .scalar::<i64>()
        .await?;
    assert_eq!(count, Some(1), "must result in exactly ONE NFS-e row");
    Ok(())
}

#[laravel::test]
async fn recovered_note_with_mismatched_identity_is_refused_with_conflito_nota(
    app: Application,
) -> laravel::Result<()> {
    let fx = national_fixture(&app).await?;
    enable_production(&fx.firm, &fx.admin).await?;
    let fake = FakeNfseProvider::new();
    let _guard = install_test_provider_for_firm(fx.firm.id, Arc::new(fake.clone()));
    let confirm = current_confirmation(fx.firm.id, fx.invoice_id).await?;

    fake.push_emit(Err(NfseTransportError::Timeout));
    let incerta = nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm, &fake).await?;

    // Returned XML has a different amount (999_900 instead of 100_000) -> MUST NOT adopt (B1)!
    let foreign = FakeNfseProvider::sample_authorized_full(
        &incerta.dps_id,
        "20269999",
        TEST_CNPJ,
        TAKER_CNPJ,
        999_900,
        laravel::now().timestamp(),
    );
    fake.push_query(Ok(QueryDpsOutcome::Found(foreign)));
    let after = nfse::reconcile_uncertain(fx.firm.id, fx.invoice_id, &fx.admin).await?;
    assert_eq!(after.status, "incerta");
    assert_eq!(after.rejection_code.as_deref(), Some("CONFLITO_NOTA"));
    let nsfe_num = db::query!("SELECT nsfe_number FROM invoices WHERE id = {fx.invoice_id}")
        .scalar::<Option<String>>()
        .await?
        .flatten();
    assert_eq!(nsfe_num, None);
    Ok(())
}

#[laravel::test]
async fn manual_recorded_nsfe_blocks_preview_and_claim_in_production(app: Application) -> laravel::Result<()> {
    let fx = national_fixture(&app).await?;
    enable_production(&fx.firm, &fx.admin).await?;
    invoicing::update_nsfe(
        fx.firm.id,
        fx.invoice_id,
        Some("MANUAL-77"),
        Some("2026-12-22"),
        None,
        fx.admin.id,
    )
    .await?;

    let preview = nfse::preview_for_invoice(fx.firm.id, fx.invoice_id).await?;
    assert!(!preview.can_issue, "B2: preview must block when manual NFS-e exists");
    let confirm = super::fixtures::confirm_from_preview(&preview);
    let fake = FakeNfseProvider::new();
    let res = nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm, &fake).await;
    assert!(res.is_err(), "B2: claim must refuse when manual NFS-e exists");
    assert!(fake.recorded_emits().is_empty());
    Ok(())
}

async fn invoice_nsfe_number(invoice_id: i64) -> laravel::Result<Option<String>> {
    Ok(db::query!("SELECT nsfe_number FROM invoices WHERE id = {invoice_id}")
        .scalar::<Option<String>>()
        .await?
        .flatten())
}

/// The part of a request that the answer is compared with: the service value of `sample_authorized`.
const SENT_REQUEST: &str =
    "<DPS><infDPS><valores><vServPrest><vServ>909.30</vServ></vServPrest></valores></infDPS></DPS>";

/// Every attempt that left ActaZ keeps the request it sent.
pub(super) async fn insert_stale_doc(
    firm_id: i64,
    invoice_id: i64,
    env: &str,
    status: &str,
    num: i64,
    dps_id: &str,
) -> laravel::Result<()> {
    let enc_taker = laravel::crypt::encrypt_string(TAKER_CNPJ)?;
    let sent = match status {
        "preparada" => None,
        _ => Some(laravel::crypt::encrypt_string(SENT_REQUEST)?),
    };
    db::query!(
        "INSERT INTO nfse_documents (
            firm_id, invoice_id, provider, environment, status, dps_series, dps_number, dps_id,
            issuer_cnpj, taker_document_encrypted, service_gross_cents, dps_xml_encrypted, created_at, updated_at
         ) VALUES (
            {firm_id}, {invoice_id}, 'sefin_nacional', {env}, {status}, '00001', {num}, {dps_id},
            {TEST_CNPJ}, {enc_taker}, 100000, {sent}, NOW() - interval '5 minutes', NOW() - interval '5 minutes'
         )"
    )
    .insert()
    .await?;
    Ok(())
}

#[laravel::test]
async fn cancel_then_reissue_in_production_updates_invoice_mirror_and_preserves_history(
    app: Application,
) -> laravel::Result<()> {
    let fx = national_fixture(&app).await?;
    enable_production(&fx.firm, &fx.admin).await?;
    let fake = FakeNfseProvider::new();
    let _guard = install_test_provider_for_firm(fx.firm.id, Arc::new(fake.clone()));
    let confirm = current_confirmation(fx.firm.id, fx.invoice_id).await?;

    let first = nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm, &fake).await?;
    let first_num = first.nfse_number.clone().expect("first number");
    nfse::cancel_authorized(
        fx.firm.id,
        fx.invoice_id,
        "1",
        "Substituicao por erro de discriminacao na primeira nota",
        &fx.admin,
    )
    .await?;
    assert_eq!(
        invoice_nsfe_number(fx.invoice_id).await?,
        None,
        "B3: clears invoice mirror"
    );

    let second = nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm, &fake).await?;
    assert_eq!(second.status, "autorizada");
    assert_ne!(second.dps_id, first.dps_id);
    let mirrored = invoice_nsfe_number(fx.invoice_id).await?;
    assert_eq!(mirrored, second.nfse_number);
    assert_ne!(mirrored.as_deref(), Some(first_num.as_str()));
    let total = db::query!("SELECT COUNT(*) FROM nfse_documents WHERE invoice_id = {fx.invoice_id}")
        .scalar::<i64>()
        .await?;
    assert_eq!(total, Some(2), "B3: history retains cancelled + active rows");
    Ok(())
}

#[laravel::test]
async fn test_environment_note_leaves_invoice_untouched_and_does_not_block_production(
    app: Application,
) -> laravel::Result<()> {
    let fx = national_fixture(&app).await?;
    let fake = FakeNfseProvider::new();
    let _guard = install_test_provider_for_firm(fx.firm.id, Arc::new(fake.clone()));
    let confirm_hom = current_confirmation(fx.firm.id, fx.invoice_id).await?;

    let hom_doc = nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm_hom, &fake).await?;
    assert_eq!(hom_doc.environment, "homologacao");
    assert_eq!(hom_doc.status, "autorizada");
    let inv_num = db::query!("SELECT nsfe_number FROM invoices WHERE id = {fx.invoice_id}")
        .scalar::<Option<String>>()
        .await?
        .flatten();
    assert_eq!(inv_num, None, "B4: homologacao must never write invoices.nsfe_*");

    // Homologation DANFSe carries SEM VALOR FISCAL banner
    let renderer = crate::common::pdf::fake_renderer(&app);
    app.get(format!("/erp/financeiro/faturamento/{}/nfse/danfse", fx.invoice_id))
        .acting_as(&fx.admin)
        .await
        .assert_ok();
    assert!(renderer.pages()[0].html.contains("SEM VALOR FISCAL"));

    // Switching to producao allows issuing a real production note for the same invoice
    enable_production(&fx.firm, &fx.admin).await?;
    let confirm_prod = current_confirmation(fx.firm.id, fx.invoice_id).await?;
    let prod_doc = nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm_prod, &fake).await?;
    assert_eq!(prod_doc.environment, "producao");
    assert_eq!(prod_doc.status, "autorizada");
    let inv_num_after = db::query!("SELECT nsfe_number FROM invoices WHERE id = {fx.invoice_id}")
        .scalar::<Option<String>>()
        .await?
        .flatten();
    assert_eq!(inv_num_after, prod_doc.nfse_number);
    Ok(())
}

#[laravel::test]
async fn stale_enviando_auto_promotes_to_incerta_and_stale_preparada_resumes_same_dps(
    app: Application,
) -> laravel::Result<()> {
    let fx = national_fixture(&app).await?;
    let fake = FakeNfseProvider::new();
    let _guard = install_test_provider_for_firm(fx.firm.id, Arc::new(fake.clone()));
    let dps_id = "DPS410690221122233300018100001000000000000077";

    insert_stale_doc(fx.firm.id, fx.invoice_id, "homologacao", "enviando", 77, dps_id).await?;
    let recovered = FakeNfseProvider::sample_authorized(dps_id, "20260077", laravel::now().timestamp());
    fake.push_query(Ok(QueryDpsOutcome::Found(recovered)));
    let resolved = nfse::reconcile_uncertain(fx.firm.id, fx.invoice_id, &fx.admin).await?;
    assert_eq!(
        resolved.status, "autorizada",
        "B5: stale enviando must recover via lookup"
    );

    let mut prod = national_settings();
    prod.environment = "producao".to_owned();
    prod.confirm_production = true;
    prod.next_dps_number = Some(78);
    nfse::save_settings(&fx.firm, &fx.admin, prod).await?;
    let prep_id = "DPS410690221122233300018100001000000000000088";
    insert_stale_doc(fx.firm.id, fx.invoice_id, "producao", "preparada", 88, prep_id).await?;
    let confirm = current_confirmation(fx.firm.id, fx.invoice_id).await?;
    let resumed = nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm, &fake).await?;
    assert_eq!(resumed.dps_id, prep_id, "B5: stale preparada must resume same dps_id");
    assert_eq!(resumed.status, "autorizada");
    Ok(())
}

#[laravel::test]
async fn summary_marks_only_abandoned_inflight_rows_as_stale(app: Application) -> laravel::Result<()> {
    let fx = national_fixture(&app).await?;
    let dps_id = "DPS410690221122233300018100001000000000000091";
    insert_stale_doc(fx.firm.id, fx.invoice_id, "homologacao", "preparada", 91, dps_id).await?;
    for status in ["preparada", "enviando"] {
        for (age_secs, expected) in [(0_i64, false), (121, true)] {
            db::query!(
                "UPDATE nfse_documents SET status = {status},
                        updated_at = NOW() - make_interval(secs => {age_secs}::double precision)
                 WHERE firm_id = {fx.firm.id} AND invoice_id = {fx.invoice_id}"
            )
            .update()
            .await?;
            let documents = nfse::latest_documents_by_invoice(fx.firm.id).await?;
            assert_eq!(
                documents[&fx.invoice_id].is_stale, expected,
                "{status} aged {age_secs}s"
            );
        }
    }
    Ok(())
}

#[laravel::test]
async fn two_concurrent_issue_clicks_produce_at_most_one_emission(app: Application) -> laravel::Result<()> {
    let fx = national_fixture(&app).await?;
    let fake = FakeNfseProvider::new();
    let confirm = current_confirmation(fx.firm.id, fx.invoice_id).await?;

    let (r1, r2) = tokio::join!(
        nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm, &fake),
        nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm, &fake),
    );
    let ok_count = usize::from(r1.is_ok()) + usize::from(r2.is_ok());
    let err_count = usize::from(r1.is_err()) + usize::from(r2.is_err());
    assert_eq!(ok_count, 1, "exactly one concurrent click may succeed");
    assert_eq!(err_count, 1, "the second concurrent click must be rejected");
    assert_eq!(fake.recorded_emits().len(), 1);
    Ok(())
}
