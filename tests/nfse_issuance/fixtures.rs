//! Complete settings and confirmations the NFS-e tests start from (#439, #459).

use app::services::nfse::routing::IBGE_SAO_PAULO;
use app::services::nfse::{self, PreviewConfirmation, TaxRulesInput, UpdateNfseSettingsInput};

use super::lifecycle_and_http::TEST_CNPJ;

pub(super) fn sao_paulo_simples_settings() -> UpdateNfseSettingsInput {
    UpdateNfseSettingsInput {
        enabled: true,
        environment: "homologacao".to_owned(),
        confirm_production: false,
        cnpj: Some(TEST_CNPJ.to_owned()),
        municipal_registration: Some("12345678".to_owned()),
        municipality_ibge: Some(IBGE_SAO_PAULO.to_owned()),
        municipality_convenio: "emissor_proprio".to_owned(),
        formerly_simples_migrated: false,
        op_simp_nac: Some("3".to_owned()),
        reg_ap_trib_sn: Some("1".to_owned()),
        reg_esp_trib: "0".to_owned(),
        national_service_code: Some("171401".to_owned()),
        municipal_service_code: None,
        nbs_code: None,
        ibscbs_c_ind_op: None,
        ibscbs_cst: None,
        ibscbs_c_class_trib: None,
        iss_rate_bps: Some(0),
        rps_taxation: None,
        own_pis_rate_bps: None,
        own_cofins_rate_bps: None,
        tax_rules: TaxRulesInput {
            simples_effective_rate_bps: Some(600),
            simples_effective_rate_month: Some("2026-12".to_owned()),
            ..TaxRulesInput::default()
        },
        dps_series: Some("00001".to_owned()),
        next_dps_number: None,
    }
}

pub(super) fn confirm_from_preview(p: &nfse::NfsePreview) -> PreviewConfirmation {
    PreviewConfirmation {
        environment: p.environment.clone(),
        settings_revision: p.settings_revision,
        service_gross_cents: p.service_gross_cents.parse().expect("gross"),
        iss_cents: p.iss_cents.parse().expect("iss"),
        irrf_cents: p.irrf_cents.parse().expect("irrf"),
        csrf_cents: p.csrf_cents.parse().expect("csrf"),
        taker_digest: p.taker_digest.clone(),
        purchase: None,
    }
}

/// Complete settings of a firm outside Simples in a city that uses the national system.
pub(super) fn national_settings() -> UpdateNfseSettingsInput {
    let mut settings = sao_paulo_simples_settings();
    settings.op_simp_nac = Some("1".to_owned());
    settings.reg_ap_trib_sn = None;
    settings.municipality_ibge = Some("4106902".to_owned());
    settings.municipality_convenio = "emissor_nacional".to_owned();
    settings.ibscbs_c_ind_op = Some("100301".to_owned());
    settings.ibscbs_cst = Some("000".to_owned());
    settings.ibscbs_c_class_trib = Some("000001".to_owned());
    settings.own_pis_rate_bps = Some(65);
    settings.own_cofins_rate_bps = Some(300);
    settings.tax_rules = TaxRulesInput {
        own_tax_base: Some("conservadora".to_owned()),
        approx_federal_bps: Some(1_345),
        approx_state_bps: Some(0),
        approx_city_bps: Some(200),
        approx_source: Some("Tabela do contador".to_owned()),
        approx_source_date: Some("2026-12-01".to_owned()),
        ..TaxRulesInput::default()
    };
    settings
}
