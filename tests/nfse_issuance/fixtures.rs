//! The firm, settings and confirmations the NFS-e tests start from (#439, #459).

use app::models::Firm;
use app::services::nfse::{self, PreviewConfirmation, TaxRulesInput, TaxStartOverride, UpdateNfseSettingsInput};
use laravel::db;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;

use super::lifecycle_and_http::{
    NfseFixture, TEST_CNPJ, emit_test_invoice_with_opts, enroll_test_certificate, seeded_firm_and_admin,
};

/// First weeks of the rules ActaZ issues national notes under.
pub(super) const TODAY: &str = "2027-03-05T15:00:00Z";
/// The fixture starts the rules on this day, so no other test depends on the date in force.
pub(super) const COMPETENCE: &str = "2027-03-01";

/// `vServ` of the fixture's note: R$ 1.000,00 at 5% ISS and the full rates of 2027.
pub(super) const SERVICE_CENTS: i64 = nfse::fake::SAMPLE_SERVICE_CENTS;

/// Complete settings of a firm outside Simples in a city that uses the national system.
pub(super) fn national_settings() -> UpdateNfseSettingsInput {
    UpdateNfseSettingsInput {
        enabled: true,
        environment: "homologacao".to_owned(),
        confirm_production: false,
        cnpj: Some(TEST_CNPJ.to_owned()),
        municipal_registration: Some("12345678".to_owned()),
        municipality_ibge: Some("4106902".to_owned()),
        municipality_convenio: "emissor_nacional".to_owned(),
        formerly_simples_migrated: false,
        op_simp_nac: Some("1".to_owned()),
        reg_ap_trib_sn: None,
        reg_esp_trib: "0".to_owned(),
        national_service_code: Some("171401".to_owned()),
        municipal_service_code: None,
        nbs_code: None,
        ibscbs_c_ind_op: Some("100301".to_owned()),
        ibscbs_cst: Some("000".to_owned()),
        ibscbs_c_class_trib: Some("000001".to_owned()),
        rps_taxation: None,
        tax_rules: TaxRulesInput {
            approx_federal_bps: Some(1_345),
            approx_state_bps: Some(0),
            approx_city_bps: Some(200),
            approx_source: Some("Tabela do contador".to_owned()),
            approx_source_date: Some("2026-12-01".to_owned()),
            ..TaxRulesInput::default()
        },
        dps_series: Some("00001".to_owned()),
        next_dps_number: None,
    }
}

pub(super) fn simples_settings() -> UpdateNfseSettingsInput {
    let mut settings = national_settings();
    settings.op_simp_nac = Some("3".to_owned());
    settings.reg_ap_trib_sn = Some("1".to_owned());
    settings
}

pub(super) fn travel(app: &Application, now: &str) -> laravel::Result<()> {
    app.travel_to(now.parse::<Timestamp>()?);
    Ok(())
}

/// Moves the start of the new rules for this application only.
pub(super) async fn start_rules_on(app: &Application, first_day: &'static str) {
    app.resolve::<TaxStartOverride>().await.set(first_day);
}

/// The firm's one ISS rate, and whether companies withhold it, as if it was saved before.
pub(super) async fn set_iss(firm_id: i64, rate_bps: Option<i32>, withheld: bool) -> laravel::Result<()> {
    db::query!("UPDATE firms SET iss_rate_bps = {rate_bps}, iss_withheld = {withheld} WHERE id = {firm_id}")
        .update()
        .await?;
    Ok(())
}

/// A firm outside Simples in the first month of the rules, with its certificate and an invoice of R$ 1.000,00 without withheld taxes.
pub(super) async fn national_fixture(app: &Application) -> laravel::Result<NfseFixture> {
    travel(app, TODAY)?;
    start_rules_on(app, COMPETENCE).await;
    let (firm, admin) = seeded_firm_and_admin().await?;
    db::query!("UPDATE firms SET tax_regime = 'lucro_presumido' WHERE id = {firm.id}")
        .update()
        .await?;
    set_iss(firm.id, Some(500), false).await?;
    let firm = Firm::query().filter(Firm::id.eq(firm.id)).first_or_fail().await?;
    let invoice_id = emit_test_invoice_with_opts(firm.id, admin.id, COMPETENCE, false).await?;
    nfse::save_settings(&firm, &admin, national_settings()).await?;
    let cert_id = enroll_test_certificate(&firm, &admin).await?;
    Ok(NfseFixture {
        firm,
        admin,
        invoice_id,
        cert_id,
    })
}

pub(super) fn confirm_from_preview(p: &nfse::NfsePreview) -> PreviewConfirmation {
    PreviewConfirmation {
        environment: p.environment.clone(),
        settings_revision: p.settings_revision,
        service_gross_cents: p.amounts.service_gross_cents.parse().expect("gross"),
        iss_cents: p.amounts.iss_cents.parse().expect("iss"),
        irrf_cents: p.amounts.irrf_cents.parse().expect("irrf"),
        csll_cents: p.amounts.csll_cents.parse().expect("csll"),
        csrf_cents: p.amounts.csrf_cents.parse().expect("csrf"),
        taker_digest: p.taker_digest.clone(),
        purchase: None,
        answers: p.answers.clone(),
        late_notice_seen: p.note_questions.late_notice.is_some(),
    }
}
