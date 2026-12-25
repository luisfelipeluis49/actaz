//! Real notes stay off until issue #459 is done: the settings, the issue request and the wire all refuse (#439).

use app::services::certificates::{LoadedA1Certificate, SecretBytes};
use app::services::nfse::provider::{CancelNfseRequest, EmitDpsRequest};
use app::services::nfse::{
    self, NFSE_PRODUCTION_RELEASED, NfseEnvironment, NfseProvider, NfseTransportError, PRODUCTION_NOT_RELEASED_MESSAGE,
    SefinNacionalProvider,
};
use laravel::db;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::json;

use crate::common::certs::generate_ecnpj_pfx;

use super::fixtures::national_fixture;
use super::lifecycle_and_http::{NfseFixture, TEST_CNPJ, current_confirmation};
use super::recheck2_fixes::enable_prod;

#[laravel::test]
async fn production_is_refused_in_settings_and_issuing_until_released(app: Application) -> laravel::Result<()> {
    const { assert!(!NFSE_PRODUCTION_RELEASED) };
    // No test provider is installed here: this firm is treated like a real one.
    let fx = national_fixture(&app).await?;
    app.get("/erp/financeiro/faturamento")
        .acting_as(&fx.admin)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("nfse_production_notice", PRODUCTION_NOT_RELEASED_MESSAGE);
    assert_settings_refuse_production(&app, &fx).await?;
    // A row already in production (saved below the handler) still cannot issue.
    enable_prod(&fx.firm, &fx.admin).await?;
    assert_issue_refuses_production(&app, &fx).await
}

async fn assert_settings_refuse_production(app: &Application, fx: &NfseFixture) -> laravel::Result<()> {
    app.patch("/erp/financeiro/faturamento/nfse/configuracoes")
        .acting_as(&fx.admin)
        .json(json!({
            "enabled": true, "environment": "producao", "confirm_production": true, "cnpj": TEST_CNPJ,
            "municipality_ibge": nfse::IBGE_SAO_PAULO, "municipality_convenio": "emissor_proprio",
            "op_simp_nac": "3", "reg_ap_trib_sn": "1", "reg_esp_trib": "0",
            "national_service_code": "171401", "dps_series": "00001"
        }))
        .await
        .assert_invalid_messages(&[("environment", PRODUCTION_NOT_RELEASED_MESSAGE)]);
    assert_eq!(nfse::get_settings(fx.firm.id).await?.environment, "homologacao");
    Ok(())
}

async fn assert_issue_refuses_production(app: &Application, fx: &NfseFixture) -> laravel::Result<()> {
    let confirm = current_confirmation(fx.firm.id, fx.invoice_id).await?;
    assert_eq!(confirm.environment, "producao");
    app.post(format!("/erp/financeiro/faturamento/{}/nfse/emissao", fx.invoice_id))
        .acting_as(&fx.admin)
        .json(json!({
            "environment": confirm.environment, "settings_revision": confirm.settings_revision,
            "service_gross_cents": confirm.service_gross_cents.to_string(),
            "iss_cents": confirm.iss_cents.to_string(), "irrf_cents": confirm.irrf_cents.to_string(),
            "csll_cents": confirm.csll_cents.to_string(), "csrf_cents": confirm.csrf_cents.to_string(),
            "taker_digest": confirm.taker_digest
        }))
        .await
        .assert_invalid_messages(&[("nfse", PRODUCTION_NOT_RELEASED_MESSAGE)]);
    let rows = db::query!("SELECT COUNT(*) FROM nfse_documents WHERE invoice_id = {fx.invoice_id}")
        .scalar::<i64>()
        .await?;
    assert_eq!(rows, Some(0), "a refused request must not reserve a number");
    Ok(())
}

/// The last barrier: with a reachable-looking address the client still refuses before it connects.
#[tokio::test]
async fn sefin_client_refuses_to_create_or_cancel_a_production_note_before_connecting() {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let base = format!("https://{}", listener.local_addr().expect("address"));
    let pfx = generate_ecnpj_pfx(TEST_CNPJ, "WirePass#2026");
    let cert = LoadedA1Certificate::open_async(
        SecretBytes::new(pfx.pfx_bytes),
        SecretBytes::from_string("WirePass#2026".to_owned()),
        Timestamp::from_second(1_797_950_000).expect("valid timestamp"),
    )
    .await
    .expect("open");
    let provider = SefinNacionalProvider::with_base_urls(base.clone(), base, None);
    let sent = provider
        .emit_dps(EmitDpsRequest {
            environment: NfseEnvironment::Producao,
            dps_id: "DPS355030821122233300018100001000000000000001",
            signed_xml: "<DPS/>",
            cert: &cert,
        })
        .await;
    assert!(matches!(sent, Err(NfseTransportError::Config(_))));
    let cancelled = provider
        .cancel_nfse(CancelNfseRequest {
            environment: NfseEnvironment::Producao,
            dps_id: "DPS355030821122233300018100001000000000000001",
            access_key: Some("355030822112223330001810000000001001261200000A7K00"),
            nfse_number: Some("20260001"),
            issuer_cnpj: TEST_CNPJ,
            issuer_im: None,
            reason_code: "1",
            reason_text: "Erro de preenchimento identificado",
            event_at_iso: "2026-12-22T15:00:00-03:00",
            cert: &cert,
        })
        .await;
    assert!(matches!(cancelled, Err(NfseTransportError::Config(_))));
    let connected = tokio::time::timeout(std::time::Duration::from_millis(50), listener.accept()).await;
    assert!(connected.is_err(), "nothing may reach the tax authority's address");
}
