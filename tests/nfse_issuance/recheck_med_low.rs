//! Re-check regression tests for MEDIUM #7-#10, LOW #11-#14, H4 stored XML, and M2/M3 lookup/cancel (#439).

use std::sync::Arc;

use app::models::{FirmUser, User};
use app::services::certificates::{SecretKey32, unwrap_dek_for_domain, wrap_dek_with_app_key_for_domain};
use app::services::nfse::custody::{FIRM_CERT_KEK_DOMAIN, PURPOSE_WRAPPED_DEK, firm_cert_aad};
use app::services::nfse::danfse::{DanfseView, build_danfse_pdf_document};
use app::services::nfse::{
    self, FakeNfseProvider, NfseEnvironment, NfseTransportError, QueryCancellationOutcome, QueryDpsOutcome,
    install_test_provider_for_firm,
};
use app::services::pdf::{self, FakePdfRenderer};
use laravel::crypt::{Cipher, Encrypted, Encrypter};
use laravel::db;
use laravel::http::client::Attachment;
use laravel::model::create;
use laravel::testing::prelude::*;

use super::lifecycle_and_http::{
    TAKER_CNPJ, current_confirmation, sao_paulo_simples_settings, setup_sao_paulo_simples_firm_and_emitted_invoice,
};

const PREVIOUS_KEY: &str = "test-only-old-key-for-nfse-439!!";

fn app_with_previous_key() -> Application {
    app::testing::configure()
        .with_env("APP_CIPHER", "AES-256-CBC")
        .with_env("APP_PREVIOUS_KEYS", PREVIOUS_KEY)
        .create()
}

async fn enable_prod(firm: &app::models::Firm, admin: &User) -> laravel::Result<()> {
    let mut prod = sao_paulo_simples_settings();
    prod.environment = "producao".to_owned();
    prod.confirm_production = true;
    nfse::save_settings(firm, admin, prod).await?;
    Ok(())
}

#[laravel::test]
async fn manual_http_form_allows_xml_only_without_number_and_date(app: Application) -> laravel::Result<()> {
    let fx = setup_sao_paulo_simples_firm_and_emitted_invoice().await?;
    let xml = b"<NFSe><infNFSe><nNFSe>900</nNFSe></infNFSe></NFSe>";
    app.patch(format!("/erp/financeiro/faturamento/{}/nsfe", fx.invoice_id))
        .acting_as(&fx.admin)
        .attach("nsfe_xml", Attachment::from_data(xml.to_vec(), "nfse.xml"))
        .await
        .assert_redirect();

    let row = db::query!(
        "SELECT nsfe_number, nsfe_issued_on::text, (nsfe_xml_encrypted IS NOT NULL)
         FROM invoices WHERE id = {fx.invoice_id}"
    )
    .select_one_as::<(Option<String>, Option<String>, bool)>()
    .await?
    .expect("invoice");
    assert_eq!(row.0, None);
    assert_eq!(row.1, None);
    assert!(row.2, "#7: manual XML-only upload must store encrypted XML");
    Ok(())
}

#[laravel::test(app = app_with_previous_key)]
async fn taker_doc_is_encrypted_rotation_rotates_real_rows_and_erasure_scrubs_rejection(
    _app: Application,
) -> laravel::Result<()> {
    let fx = setup_sao_paulo_simples_firm_and_emitted_invoice().await?;
    let fake = FakeNfseProvider::new();
    fake.push_emit(Ok(nfse::EmitDpsOutcome::Rejected {
        code: "E0588".to_owned(),
        message: "Erro detalhado com dado".to_owned(),
    }));
    let confirm = current_confirmation(fx.firm.id, fx.invoice_id).await?;
    let doc = nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm, &fake).await?;

    let raw_taker = db::query!("SELECT taker_document_encrypted FROM nfse_documents WHERE id = {doc.id}")
        .scalar::<Option<String>>()
        .await?
        .flatten()
        .expect("encrypted taker");
    assert!(
        !raw_taker.contains(TAKER_CNPJ),
        "#8: taker_document must not be plaintext"
    );

    rewrap_row_with_previous_key(fx.firm.id, fx.cert_id, doc.id).await?;
    let rotated = nfse::rotate_encrypted_fields().await?;
    assert!(
        rotated >= 2,
        "#8: must rotate both cert and nfse_document rows, got {rotated}"
    );
    assert_rotated_and_scrubbed(fx.firm.id, fx.cert_id, fx.invoice_id, doc.id).await
}

async fn rewrap_row_with_previous_key(firm_id: i64, cert_id: i64, doc_id: i64) -> laravel::Result<()> {
    let old = Encrypter::new(PREVIOUS_KEY, Cipher::Aes256Cbc)?;
    let old_taker = old.encrypt_string(TAKER_CNPJ)?;
    let old_dps = old.encrypt_string("<DPS/>")?;
    let old_reason = old.encrypt_string("Motivo com o nome de alguem")?;
    db::query!(
        "UPDATE nfse_documents SET taker_document_encrypted = {old_taker}, dps_xml_encrypted = {old_dps},
                cancellation_reason_encrypted = {old_reason}
         WHERE id = {doc_id}"
    )
    .update()
    .await?;

    let aad = firm_cert_aad(firm_id, cert_id, PURPOSE_WRAPPED_DEK);
    let dek = SecretKey32::new([7u8; 32]);
    let old_wrapped = wrap_dek_with_app_key_for_domain(FIRM_CERT_KEK_DOMAIN, old.key(), &aad, &dek)?;
    db::query!("UPDATE firm_certificates SET wrapped_dek = {old_wrapped} WHERE id = {cert_id}")
        .update()
        .await?;
    Ok(())
}

async fn assert_rotated_and_scrubbed(firm_id: i64, cert_id: i64, invoice_id: i64, doc_id: i64) -> laravel::Result<()> {
    let wrapped = db::query!("SELECT wrapped_dek FROM firm_certificates WHERE id = {cert_id}")
        .scalar::<Option<String>>()
        .await?
        .flatten()
        .expect("wrapped_dek");
    let aad = firm_cert_aad(firm_id, cert_id, PURPOSE_WRAPPED_DEK);
    let (dek, used_prev) = unwrap_dek_for_domain(FIRM_CERT_KEK_DOMAIN, &aad, &wrapped)?;
    assert!(!used_prev, "#8: wrapped_dek must now use current APP_KEY");
    assert_eq!(dek.as_bytes(), &[7u8; 32]);

    type Sealed = Option<Encrypted<String>>;
    let after = db::query!(
        "SELECT taker_document_encrypted, dps_xml_encrypted, cancellation_reason_encrypted
         FROM nfse_documents WHERE id = {doc_id}"
    )
    .select_one_as::<(Sealed, Sealed, Sealed)>()
    .await?
    .expect("doc");
    assert!(!after.0.as_ref().expect("taker").uses_previous_key());
    assert_eq!(after.0.as_ref().expect("taker").as_str(), TAKER_CNPJ);
    assert!(!after.1.as_ref().expect("dps").uses_previous_key());
    assert!(!after.2.as_ref().expect("reason").uses_previous_key());
    assert_scrubbed_on_erasure(firm_id, invoice_id, doc_id).await
}

async fn assert_scrubbed_on_erasure(firm_id: i64, invoice_id: i64, doc_id: i64) -> laravel::Result<()> {
    let contact_id = db::query!("SELECT client_contact_id FROM invoices WHERE id = {invoice_id}")
        .scalar::<i64>()
        .await?
        .expect("contact");
    nfse::scrub_contact_on_erasure(firm_id, contact_id).await?;
    let scrubbed = db::query!(
        "SELECT (taker_document_encrypted IS NULL AND dps_xml_encrypted IS NULL
                 AND cancellation_reason_encrypted IS NULL
                 AND rejection_message IS NULL AND rejection_guidance IS NULL)
         FROM nfse_documents WHERE id = {doc_id}"
    )
    .scalar::<bool>()
    .await?;
    assert_eq!(
        scrubbed,
        Some(true),
        "#8: erasure must scrub taker, XML, and rejection text"
    );
    Ok(())
}

#[laravel::test]
async fn taker_change_between_preview_and_click_is_refused(_app: Application) -> laravel::Result<()> {
    let fx = setup_sao_paulo_simples_firm_and_emitted_invoice().await?;
    let confirm = current_confirmation(fx.firm.id, fx.invoice_id).await?;
    let contact_id = db::query!("SELECT client_contact_id FROM invoices WHERE id = {fx.invoice_id}")
        .scalar::<i64>()
        .await?
        .expect("contact");
    db::query!("UPDATE contacts SET name = 'Outro Tomador Ltda' WHERE id = {contact_id}")
        .update()
        .await?;

    let fake = FakeNfseProvider::new();
    let res = nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm, &fake).await;
    assert!(res.is_err(), "#9: taker rename after preview must be refused");
    assert!(fake.recorded_emits().is_empty());
    Ok(())
}

#[laravel::test]
async fn series_switch_a_to_b_to_a_blocks_reusing_lower_dps_number(_app: Application) -> laravel::Result<()> {
    let fx = setup_sao_paulo_simples_firm_and_emitted_invoice().await?;
    let fake = FakeNfseProvider::new();
    let confirm = current_confirmation(fx.firm.id, fx.invoice_id).await?;
    nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm, &fake).await?;

    let mut series_b = sao_paulo_simples_settings();
    series_b.dps_series = Some("00002".to_owned());
    series_b.next_dps_number = Some(1);
    nfse::save_settings(&fx.firm, &fx.admin, series_b).await?;

    let mut back_low = sao_paulo_simples_settings();
    back_low.dps_series = Some("00001".to_owned());
    back_low.next_dps_number = Some(1);
    assert!(
        nfse::save_settings(&fx.firm, &fx.admin, back_low).await.is_err(),
        "#10: switching A->B->A must block next_dps_number <= max used (1)"
    );

    let mut back_ok = sao_paulo_simples_settings();
    back_ok.dps_series = Some("00001".to_owned());
    back_ok.next_dps_number = Some(2);
    assert_eq!(
        nfse::save_settings(&fx.firm, &fx.admin, back_ok).await?.next_dps_number,
        2
    );
    Ok(())
}

#[laravel::test]
async fn resaving_production_settings_preserves_original_confirmer_and_timestamp(
    _app: Application,
) -> laravel::Result<()> {
    let fx = setup_sao_paulo_simples_firm_and_emitted_invoice().await?;
    enable_prod(&fx.firm, &fx.admin).await?;
    let before = db::query!(
        "SELECT production_confirmed_at::text, production_confirmed_by FROM firm_nfse_settings WHERE firm_id = {fx.firm.id}"
    )
    .select_one_as::<(Option<String>, Option<i64>)>()
    .await?
    .expect("settings");
    assert_eq!(before.1, Some(fx.admin.id));

    let admin_b = create_second_admin(fx.firm.id).await?;
    let mut updated = sao_paulo_simples_settings();
    updated.environment = "producao".to_owned();
    updated.confirm_production = false;
    updated.municipal_registration = Some("87654321".to_owned());
    nfse::save_settings(&fx.firm, &admin_b, updated).await?;

    let after = db::query!(
        "SELECT production_confirmed_at::text, production_confirmed_by FROM firm_nfse_settings WHERE firm_id = {fx.firm.id}"
    )
    .select_one_as::<(Option<String>, Option<i64>)>()
    .await?
    .expect("settings");
    assert_eq!(
        after.0, before.0,
        "#11: production_confirmed_at must not be overwritten"
    );
    assert_eq!(
        after.1,
        Some(fx.admin.id),
        "#11: production_confirmed_by must stay first admin"
    );
    Ok(())
}

async fn create_second_admin(firm_id: i64) -> laravel::Result<User> {
    let user = create!(User::factory() {}).await?;
    let profile_id = db::query!("SELECT id FROM profiles WHERE name = 'Administrator' LIMIT 1")
        .scalar::<i64>()
        .await?
        .expect("admin profile");
    create!(FirmUser {
        firm_id: firm_id,
        user_id: user.id,
        profile_id: profile_id,
        active: true,
    })
    .await?;
    Ok(user)
}

#[laravel::test]
async fn test_issue_after_cancelled_prod_returns_test_doc_and_list_surfaces_uncertain_test(
    _app: Application,
) -> laravel::Result<()> {
    let fx = setup_sao_paulo_simples_firm_and_emitted_invoice().await?;
    enable_prod(&fx.firm, &fx.admin).await?;
    let fake = FakeNfseProvider::new();
    let _guard = install_test_provider_for_firm(fx.firm.id, Arc::new(fake.clone()));
    let prod_confirm = current_confirmation(fx.firm.id, fx.invoice_id).await?;
    nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &prod_confirm, &fake).await?;
    nfse::cancel_authorized(
        fx.firm.id,
        fx.invoice_id,
        "1",
        "Cancelamento em producao antes de teste",
        &fx.admin,
    )
    .await?;

    // Switch to homologacao and issue a test note -> must return the new homologacao doc, not old cancelada prod doc
    nfse::save_settings(&fx.firm, &fx.admin, sao_paulo_simples_settings()).await?;
    let hom_confirm = current_confirmation(fx.firm.id, fx.invoice_id).await?;
    fake.push_emit(Err(NfseTransportError::Timeout));
    let hom_doc = nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &hom_confirm, &fake).await?;
    assert_eq!(hom_doc.environment, "homologacao", "#14: must return handled doc_id");
    assert_eq!(hom_doc.status, "incerta");

    let primary = nfse::latest_documents_by_invoice(fx.firm.id).await?;
    assert_eq!(
        primary[&fx.invoice_id].id, hom_doc.id,
        "#14: unresolved test note not hidden behind cancelled prod"
    );
    let test_map = nfse::latest_test_documents_by_invoice(fx.firm.id).await?;
    assert_eq!(test_map[&fx.invoice_id].id, hom_doc.id);
    Ok(())
}

#[laravel::test]
async fn h4_resend_sends_stored_xml_even_after_settings_change(_app: Application) -> laravel::Result<()> {
    let fx = setup_sao_paulo_simples_firm_and_emitted_invoice().await?;
    let fake = FakeNfseProvider::new();
    let _guard = install_test_provider_for_firm(fx.firm.id, Arc::new(fake.clone()));
    let confirm1 = current_confirmation(fx.firm.id, fx.invoice_id).await?;

    fake.push_emit(Err(NfseTransportError::Timeout));
    nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm1, &fake).await?;
    fake.push_query(Ok(QueryDpsOutcome::NotFound));
    nfse::reconcile_uncertain(fx.firm.id, fx.invoice_id, &fx.admin).await?;

    // Mutate IM so any fresh XML build would emit `<IM>99998888</IM>` instead of `<IM>12345678</IM>`
    let mut changed = sao_paulo_simples_settings();
    changed.municipal_registration = Some("99998888".to_owned());
    nfse::save_settings(&fx.firm, &fx.admin, changed).await?;
    let confirm2 = current_confirmation(fx.firm.id, fx.invoice_id).await?;

    nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm2, &fake).await?;
    let emits = fake.recorded_emits();
    assert_eq!(emits.len(), 2);
    assert_eq!(
        emits[1].signed_xml, emits[0].signed_xml,
        "H4: must resend byte-for-byte stored XML"
    );
    assert!(emits[1].signed_xml.contains("<IM>12345678</IM>"));
    assert!(!emits[1].signed_xml.contains("<IM>99998888</IM>"));
    Ok(())
}

#[laravel::test]
async fn lookup_and_cancel_use_docs_own_environment_and_respect_custody_gate(_app: Application) -> laravel::Result<()> {
    let fx = setup_sao_paulo_simples_firm_and_emitted_invoice().await?;
    enable_prod(&fx.firm, &fx.admin).await?;
    let fake = FakeNfseProvider::new();
    let _guard = install_test_provider_for_firm(fx.firm.id, Arc::new(fake.clone()));
    let confirm = current_confirmation(fx.firm.id, fx.invoice_id).await?;
    nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm, &fake).await?;

    nfse::save_settings(&fx.firm, &fx.admin, sao_paulo_simples_settings()).await?;
    fake.push_cancel(Err(NfseTransportError::Timeout));
    nfse::cancel_authorized(
        fx.firm.id,
        fx.invoice_id,
        "1",
        "Cancelamento em producao apos troca de ambiente",
        &fx.admin,
    )
    .await?;
    assert_eq!(fake.recorded_cancels()[0].environment, "producao");
    assert_custody_gate_and_prod_env_on_lookup(&fx, &fake).await
}

async fn assert_custody_gate_and_prod_env_on_lookup(
    fx: &super::lifecycle_and_http::NfseFixture,
    fake: &FakeNfseProvider,
) -> laravel::Result<()> {
    db::query!(
        "UPDATE nfse_documents SET last_request_at = NOW() - interval '5 minutes' WHERE invoice_id = {fx.invoice_id}"
    )
    .update()
    .await?;
    nfse::set_firm_cert_custody(&fx.firm, &fx.admin, false, false).await?;
    assert!(
        nfse::reconcile_uncertain(fx.firm.id, fx.invoice_id, &fx.admin)
            .await
            .is_err()
    );

    nfse::set_firm_cert_custody(&fx.firm, &fx.admin, true, true).await?;
    fake.push_cancel_query(Ok(QueryCancellationOutcome::Cancelled {
        event_xml: "<evento><infEvento><cStat>135</cStat><e101101/></infEvento></evento>".to_owned(),
    }));
    nfse::reconcile_uncertain(fx.firm.id, fx.invoice_id, &fx.admin).await?;
    assert_eq!(fake.recorded_cancel_query_envs(), vec!["producao".to_owned()]);
    Ok(())
}

#[tokio::test]
async fn danfse_footer_prints_the_percentages_of_the_note() {
    let renderer = FakePdfRenderer::new();
    let _ = pdf::render(&*renderer, build_danfse_pdf_document(&sample_danfse_view()))
        .await
        .expect("pdf");
    let html = &renderer.pages()[0].html;
    assert!(
        html.contains("Tributos aproximados (Lei nº 12.741/2012): federais 13,45%, estaduais 0,00%, municipais 2,00%.")
    );
}

fn sample_danfse_view() -> DanfseView {
    DanfseView {
        environment: NfseEnvironment::Producao,
        status: "autorizada".to_owned(),
        nfse_number: "20260001".to_owned(),
        access_key: "355030822112223330001810000000001001261200000A7K00".to_owned(),
        dps_id: "DPS355030821122233300018100001000000000000001".to_owned(),
        issued_on_br: "22/12/2026".to_owned(),
        competence_br: "12/2026".to_owned(),
        issuer_name: "Escritorio Modelo".to_owned(),
        issuer_cnpj: "11222333000181".to_owned(),
        issuer_im: Some("12345678".to_owned()),
        municipality_ibge: "3550308".to_owned(),
        taker_name: "Cliente Modelo".to_owned(),
        taker_document: "99.999.999/0001-91".to_owned(),
        service_code: "171401".to_owned(),
        service_description: "Honorarios".to_owned(),
        gross_cents: 100_000,
        iss_cents: 0,
        irrf_cents: 0,
        csrf_cents: 0,
        net_cents: 100_000,
        tax_regime_label: "Simples Nacional (ME/EPP)".to_owned(),
        iss_fixo: false,
        total_taxes: "federais 13,45%, estaduais 0,00%, municipais 2,00%.".to_owned(),
    }
}
