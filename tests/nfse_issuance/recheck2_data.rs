//! Second re-check tests (part 2): M3 (safe conflict close), M4 (missing date stores XML),
//! F1 (alphanumeric CNPJ), F2 (cross-env sequence max), F5 (HMAC taker digest), and Date (note XML local date) (#439).

use std::sync::Arc;

use app::services::nfse::note_verify::{ExpectedNoteIdentity, verify_authorized_note_matches_doc};
use app::services::nfse::xml::{DpsPayload, TakerData, build_dps_id, build_dps_xml};
use app::services::nfse::{
    self, EmitDpsOutcome, FakeNfseProvider, NfseEnvironment, NfseTransportError, install_test_provider_for_firm,
};
use app::services::payments;
use laravel::crypt;
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::json;
use sha2::{Digest, Sha256};

use super::lifecycle_and_http::{
    TAKER_CNPJ, TEST_CNPJ, current_confirmation, sao_paulo_simples_settings,
    setup_sao_paulo_simples_firm_and_emitted_invoice,
};
use super::recheck2_fixes::enable_prod;

const ALPHANUM_CNPJ: &str = "12ABC34501DE35";

#[laravel::test]
async fn m3_conflict_close_refuses_unparseable_xml_and_finalizes_matching_note_as_authorized(
    app: Application,
) -> laravel::Result<()> {
    let fx = setup_sao_paulo_simples_firm_and_emitted_invoice().await?;
    enable_prod(&fx.firm, &fx.admin).await?;
    let fake = FakeNfseProvider::new();
    let _guard = install_test_provider_for_firm(fx.firm.id, Arc::new(fake.clone()));
    let confirm = current_confirmation(fx.firm.id, fx.invoice_id).await?;
    fake.push_emit(Err(NfseTransportError::Timeout));
    let incerta = nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm, &fake).await?;

    let bad_xml = crypt::encrypt_string("<NFSe><broken")?;
    db::query!(
        "UPDATE nfse_documents SET rejection_code = 'CONFLITO_NOTA', authorized_xml_encrypted = {bad_xml} WHERE id = {incerta.id}"
    )
    .update()
    .await?;
    let path = format!("/erp/financeiro/faturamento/{}/nfse/conflito", fx.invoice_id);
    app.post(&path)
        .acting_as(&fx.admin)
        .json(json!({ "reason_text": "Tentativa com XML corrompido ou ilegivel", "confirm_not_ours": true }))
        .await
        .assert_status(422);

    assert_matching_xml_finalizes_instead_of_closing(&app, &fx, incerta.id, &incerta.dps_id).await
}

async fn assert_matching_xml_finalizes_instead_of_closing(
    app: &Application,
    fx: &super::lifecycle_and_http::NfseFixture,
    doc_id: i64,
    dps_id: &str,
) -> laravel::Result<()> {
    let ours = FakeNfseProvider::sample_authorized_for_env(
        NfseEnvironment::Producao,
        dps_id,
        "20264444",
        TEST_CNPJ,
        TAKER_CNPJ,
        100_000,
        laravel::now().timestamp(),
    );
    let enc_ours = crypt::encrypt_string(&ours.xml)?;
    let ours_key = ours.access_key.as_deref();
    db::query!(
        "UPDATE nfse_documents SET access_key = {ours_key}, nfse_number = '20264444',
                authorized_xml_encrypted = {enc_ours} WHERE id = {doc_id}"
    )
    .update()
    .await?;
    app.post(format!("/erp/financeiro/faturamento/{}/nfse/conflito", fx.invoice_id))
        .acting_as(&fx.admin)
        .json(json!({ "reason_text": "Tentativa equivocada sobre nota que e nossa", "confirm_not_ours": true }))
        .await
        .assert_status(422);

    let after = nfse::latest_documents_by_invoice(fx.firm.id).await?;
    assert_eq!(after[&fx.invoice_id].status, "autorizada");
    let inv_num = db::query!("SELECT nsfe_number FROM invoices WHERE id = {fx.invoice_id}")
        .scalar::<Option<String>>()
        .await?
        .flatten();
    assert_eq!(inv_num.as_deref(), Some("20264444"));
    Ok(())
}

#[laravel::test]
async fn m4_authorized_note_with_missing_date_stores_xml_and_waits_out_of_sync(
    _app: Application,
) -> laravel::Result<()> {
    let fx = setup_sao_paulo_simples_firm_and_emitted_invoice().await?;
    enable_prod(&fx.firm, &fx.admin).await?;
    let fake = FakeNfseProvider::new();
    let confirm = current_confirmation(fx.firm.id, fx.invoice_id).await?;
    let dps_id = "DPS355030821122233300018100001000000000000001";
    let no_date = FakeNfseProvider::sample_authorized_with_dh_proc(
        NfseEnvironment::Producao,
        dps_id,
        "20265555",
        TEST_CNPJ,
        TAKER_CNPJ,
        100_000,
        None,
    );
    let expected_key = no_date.access_key.clone();
    fake.push_emit(Ok(EmitDpsOutcome::Authorized(no_date)));

    let doc = nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm, &fake).await?;
    assert_eq!(doc.status, "autorizada");
    assert_eq!(doc.access_key, expected_key);
    assert!(doc.has_authorized_xml);
    assert!(doc.invoice_out_of_sync);
    assert_eq!(doc.rejection_code.as_deref(), Some("DATA_EMISSAO_AUSENTE"));
    let inv_num = db::query!("SELECT nsfe_number FROM invoices WHERE id = {fx.invoice_id}")
        .scalar::<Option<String>>()
        .await?
        .flatten();
    assert_eq!(inv_num, None);
    Ok(())
}

#[laravel::test]
async fn date_finalize_preserves_note_xml_local_date_for_manaus_and_noronha(_app: Application) -> laravel::Result<()> {
    let fx = setup_sao_paulo_simples_firm_and_emitted_invoice().await?;
    enable_prod(&fx.firm, &fx.admin).await?;
    let fake = FakeNfseProvider::new();
    let _guard = install_test_provider_for_firm(fx.firm.id, Arc::new(fake.clone()));
    let confirm = current_confirmation(fx.firm.id, fx.invoice_id).await?;

    // Manaus (-04:00): 2026-06-15T23:30:00-04:00 is 2026-06-16 in UTC-3 -> must stay 2026-06-15
    assert_note_xml_date(&fx, &fake, &confirm, 1, "2026-06-15T23:30:00-04:00", "2026-06-15").await?;
    nfse::cancel_authorized(
        fx.firm.id,
        fx.invoice_id,
        "1",
        "Cancelamento para teste Noronha",
        &fx.admin,
    )
    .await?;
    // Fernando de Noronha (-02:00): 2026-06-16T00:30:00-02:00 is 2026-06-15 in UTC-3 -> must stay 2026-06-16
    assert_note_xml_date(&fx, &fake, &confirm, 2, "2026-06-16T00:30:00-02:00", "2026-06-16").await
}

async fn assert_note_xml_date(
    fx: &super::lifecycle_and_http::NfseFixture,
    fake: &FakeNfseProvider,
    confirm: &nfse::PreviewConfirmation,
    seq: i64,
    dh_proc: &str,
    expected_date: &str,
) -> laravel::Result<()> {
    let dps_id = format!("DPS355030821122233300018100001{seq:015}");
    let note = FakeNfseProvider::sample_authorized_with_dh_proc(
        NfseEnvironment::Producao,
        &dps_id,
        &format!("2026061{seq}"),
        TEST_CNPJ,
        TAKER_CNPJ,
        100_000,
        Some(dh_proc),
    );
    fake.push_emit(Ok(EmitDpsOutcome::Authorized(note)));
    nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, confirm, fake).await?;
    let issued_on = db::query!("SELECT nsfe_issued_on::text FROM invoices WHERE id = {fx.invoice_id}")
        .scalar::<Option<String>>()
        .await?
        .flatten();
    assert_eq!(issued_on.as_deref(), Some(expected_date));
    Ok(())
}

#[laravel::test]
async fn f1_alphanumeric_cnpj_refused_in_preview_and_xml_never_shortened(_app: Application) -> laravel::Result<()> {
    assert!(build_dps_id("3550308", ALPHANUM_CNPJ, "00001", 1).is_err());
    let fx = setup_sao_paulo_simples_firm_and_emitted_invoice().await?;
    let contact_id = db::query!("SELECT client_contact_id FROM invoices WHERE id = {fx.invoice_id}")
        .scalar::<i64>()
        .await?
        .expect("contact");
    let member_id = crate::common::finance::member_id(fx.firm.id, fx.admin.id).await?;
    payments::save_payer_document(fx.firm.id, contact_id, "cnpj", ALPHANUM_CNPJ, member_id, fx.admin.id).await?;

    let p_taker = nfse::preview_for_invoice(fx.firm.id, fx.invoice_id).await?;
    assert!(!p_taker.can_issue && p_taker.blocking_issues.iter().any(|m| m.contains("alfanumérico")));

    payments::save_payer_document(fx.firm.id, contact_id, "cnpj", TAKER_CNPJ, member_id, fx.admin.id).await?;
    let mut alpha_issuer = sao_paulo_simples_settings();
    alpha_issuer.cnpj = Some(ALPHANUM_CNPJ.to_owned());
    nfse::save_settings(&fx.firm, &fx.admin, alpha_issuer).await?;
    let p_issuer = nfse::preview_for_invoice(fx.firm.id, fx.invoice_id).await?;
    assert!(!p_issuer.can_issue && p_issuer.blocking_issues.iter().any(|m| m.contains("alfanumérico")));

    assert_xml_builder_refuses_alphanum();
    assert_note_verify_preserves_alphanum_letters();
    Ok(())
}

fn assert_xml_builder_refuses_alphanum() {
    let payload = DpsPayload {
        environment: NfseEnvironment::Homologacao,
        issued_at_iso: "2026-12-22T14:30:00-03:00".to_owned(),
        competence_date: "2026-12-01".to_owned(),
        dps_series: "00001".to_owned(),
        dps_number: 1,
        dps_id: "DPS355030821122233300018100001000000000000001".to_owned(),
        municipality_ibge: "3550308".to_owned(),
        issuer_cnpj: TEST_CNPJ.to_owned(),
        municipal_registration: None,
        op_simp_nac: "3".to_owned(),
        reg_ap_trib_sn: Some("1".to_owned()),
        reg_esp_trib: "0".to_owned(),
        taker: Some(TakerData {
            document_kind: "cnpj".to_owned(),
            document_digits: ALPHANUM_CNPJ.to_owned(),
            name: "Cliente Alfa".to_owned(),
            email: None,
            address: None,
            personal_use: None,
        }),
        national_service_code: "171401".to_owned(),
        municipal_service_code: None,
        nbs_code: None,
        ibscbs: None,
        public_body_payer: false,
        service_description: "Servicos".to_owned(),
        service_gross_cents: 100_000,
        iss_retained: false,
        iss_rate_bps: None,
        irrf_cents: 0,
        csrf_cents: 0,
    };
    assert!(build_dps_xml(&payload).is_err());
}

fn assert_note_verify_preserves_alphanum_letters() {
    let dps_id = "DPS355030821122233300018100001000000000000001";
    let note = FakeNfseProvider::sample_authorized_for_env(
        NfseEnvironment::Homologacao,
        dps_id,
        "10",
        TEST_CNPJ,
        ALPHANUM_CNPJ,
        100_000,
        laravel::now().timestamp(),
    );
    let exp_same = ExpectedNoteIdentity {
        dps_id,
        issuer_cnpj: TEST_CNPJ,
        taker_document_digits: Some(ALPHANUM_CNPJ),
        service_gross_cents: 100_000,
        signed_request_xml: None,
    };
    let exp_diff = ExpectedNoteIdentity {
        taker_document_digits: Some("12XYZ34501DE35"),
        ..exp_same
    };
    assert!(verify_authorized_note_matches_doc(&note, &exp_same).is_ok());
    assert!(verify_authorized_note_matches_doc(&note, &exp_diff).is_err());
}

#[laravel::test]
async fn f2_max_used_dps_number_blocks_reuse_across_environments(_app: Application) -> laravel::Result<()> {
    let fx = setup_sao_paulo_simples_firm_and_emitted_invoice().await?;
    let fake = FakeNfseProvider::new();
    let confirm = current_confirmation(fx.firm.id, fx.invoice_id).await?;
    nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &confirm, &fake).await?;

    let mut s2 = sao_paulo_simples_settings();
    s2.dps_series = Some("00002".to_owned());
    s2.next_dps_number = Some(1);
    nfse::save_settings(&fx.firm, &fx.admin, s2).await?;

    let mut prod_low = sao_paulo_simples_settings();
    prod_low.environment = "producao".to_owned();
    prod_low.confirm_production = true;
    prod_low.dps_series = Some("00001".to_owned());
    prod_low.next_dps_number = Some(1);
    assert!(nfse::save_settings(&fx.firm, &fx.admin, prod_low).await.is_err());

    let mut prod_ok = sao_paulo_simples_settings();
    prod_ok.environment = "producao".to_owned();
    prod_ok.confirm_production = true;
    prod_ok.dps_series = Some("00001".to_owned());
    prod_ok.next_dps_number = Some(2);
    assert_eq!(
        nfse::save_settings(&fx.firm, &fx.admin, prod_ok).await?.next_dps_number,
        2
    );
    Ok(())
}

#[laravel::test]
async fn f5_taker_digest_is_app_key_hmac_not_plain_sha256(_app: Application) -> laravel::Result<()> {
    let fx = setup_sao_paulo_simples_firm_and_emitted_invoice().await?;
    let preview = nfse::preview_for_invoice(fx.firm.id, fx.invoice_id).await?;
    let mut hasher = Sha256::new();
    hasher.update(preview.taker_name.trim().as_bytes());
    hasher.update(b"\0cnpj\0");
    hasher.update(TAKER_CNPJ.as_bytes());
    let plain_sha256 = hex::encode(hasher.finalize());
    assert_ne!(preview.taker_digest, plain_sha256);

    let mut forged = current_confirmation(fx.firm.id, fx.invoice_id).await?;
    forged.taker_digest = plain_sha256;
    let fake = FakeNfseProvider::new();
    assert!(
        nfse::issue_for_invoice(fx.firm.id, fx.invoice_id, &fx.admin, &forged, &fake)
            .await
            .is_err()
    );
    Ok(())
}
