//! Who issues through the city, and what the city needs before a number is claimed (#439).

use app::services::nfse::sao_paulo::refusals::{is_cancellation_refusal, is_issue_refusal};
use app::services::nfse::{self, UpdateNfseSettingsInput, routing::IBGE_SAO_PAULO};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::{Value, json};

use super::fixtures::set_iss;
use super::lifecycle_and_http::{TEST_CNPJ, emit_test_invoice_with_opts};
use super::recheck_high::forget_invoice_iss_rate;
use super::sao_paulo_flow::{city_firm, sao_paulo_city_settings};

const SETTINGS: &str = "/erp/financeiro/faturamento/nfse/configuracoes";

fn settings_body(changes: Value) -> Value {
    let mut body = json!({
        "enabled": true, "environment": "homologacao", "confirm_production": false, "cnpj": TEST_CNPJ,
        "municipal_registration": "1.234.567-8", "municipality_ibge": IBGE_SAO_PAULO,
        "municipality_convenio": "desconhecido", "op_simp_nac": "1", "reg_esp_trib": "0",
        "municipal_service_code": "03220", "nbs_code": "113011000", "ibscbs_c_ind_op": "030101",
        "ibscbs_cst": "000", "ibscbs_c_class_trib": "000001",
        "rps_taxation": "T", "own_pis_rate_percent": "0.65", "own_cofins_rate_percent": "3.00",
        "dps_series": "00001"
    });
    let fields = body.as_object_mut().expect("object");
    fields.extend(changes.as_object().expect("object").clone());
    body
}

type Change = fn(&mut UpdateNfseSettingsInput);

#[laravel::test]
async fn settings_store_the_city_fields_and_refuse_what_the_city_would(app: Application) -> laravel::Result<()> {
    let fx = city_firm(&app, "homologacao").await?;
    app.patch(SETTINGS)
        .acting_as(&fx.admin)
        .json(settings_body(
            json!({ "own_pis_rate_percent": "1.65", "own_cofins_rate_percent": "0" }),
        ))
        .await
        .assert_redirect();
    let saved = nfse::get_settings(fx.firm.id).await?;
    assert_eq!(saved.rps_taxation.as_deref(), Some("T"));
    assert_eq!(
        (saved.own_pis_rate_bps, saved.own_cofins_rate_bps),
        (Some(165), Some(0))
    );

    for (field, value) in [
        ("municipal_registration", "123456789"),
        ("municipal_service_code", "171401"),
        ("rps_taxation", "I"),
        ("own_pis_rate_percent", "abc"),
        ("own_cofins_rate_percent", "10.00"),
    ] {
        app.patch(SETTINGS)
            .acting_as(&fx.admin)
            .json(settings_body(json!({ field: value })))
            .await
            .assert_invalid(&[field]);
    }
    set_iss(fx.firm.id, Some(100), true).await?;
    app.patch(SETTINGS)
        .acting_as(&fx.admin)
        .json(settings_body(json!({})))
        .await
        .assert_invalid(&["iss_rate_percent"]);
    Ok(())
}

#[laravel::test]
async fn city_limits_do_not_apply_to_the_national_system(app: Application) -> laravel::Result<()> {
    let fx = city_firm(&app, "homologacao").await?;
    set_iss(fx.firm.id, Some(100), true).await?;
    app.patch(SETTINGS)
        .acting_as(&fx.admin)
        .json(settings_body(json!({
            "op_simp_nac": "3", "reg_ap_trib_sn": "1", "municipal_registration": "123456789",
            "national_service_code": "171401"
        })))
        .await
        .assert_redirect();
    Ok(())
}

async fn issues_with(
    fx: &super::lifecycle_and_http::NfseFixture,
    change: fn(&mut UpdateNfseSettingsInput),
) -> laravel::Result<(Option<String>, String)> {
    let mut settings = sao_paulo_city_settings("homologacao");
    change(&mut settings);
    nfse::save_settings(&fx.firm, &fx.admin, settings).await?;
    let preview = nfse::preview_for_invoice(fx.firm.id, fx.invoice_id).await?;
    Ok((preview.provider_code, preview.blocking_issues.join("\n")))
}

const MISSING_CITY_DATA: [(Change, &str); 8] = [
    (|s| s.municipal_registration = None, "Inscrição Municipal"),
    (|s| s.municipal_service_code = None, "código de serviço municipal"),
    (|s| s.nbs_code = None, "código NBS"),
    (|s| s.rps_taxation = None, "tributação do RPS"),
    (|s| s.own_pis_rate_bps = None, "PIS do escritório"),
    (|s| s.own_cofins_rate_bps = None, "COFINS do escritório"),
    (
        |s| {
            s.ibscbs_c_ind_op = None;
            s.ibscbs_cst = None;
            s.ibscbs_c_class_trib = None;
        },
        "cIndOp",
    ),
    (|s| s.reg_esp_trib = "6".to_owned(), "sociedade de profissionais"),
];

#[laravel::test]
async fn the_firm_decides_the_provider_and_missing_city_data_blocks_the_note(app: Application) -> laravel::Result<()> {
    let fx = city_firm(&app, "homologacao").await?;
    let (provider, issues) = issues_with(&fx, |_| {}).await?;
    assert_eq!((provider.as_deref(), issues.as_str()), (Some("sao_paulo"), ""));

    // The city signed the national convênio and still issues for firms outside Simples.
    let (provider, _) = issues_with(&fx, |s| s.municipality_convenio = "emissor_nacional".to_owned()).await?;
    assert_eq!(provider.as_deref(), Some("sao_paulo"));
    let (provider, _) = issues_with(&fx, |s| {
        s.formerly_simples_migrated = true;
        s.national_service_code = Some("171401".to_owned());
    })
    .await?;
    assert_eq!(provider.as_deref(), Some("sefin_nacional"));

    // Without the rate the invoice was issued with, the city needs the one in the settings.
    forget_invoice_iss_rate(fx.invoice_id).await?;
    for (change, expected) in MISSING_CITY_DATA {
        let (provider, issues) = issues_with(&fx, change).await?;
        assert_eq!(provider.as_deref(), Some("sao_paulo"));
        assert!(issues.contains(expected), "{expected}: {issues}");
    }
    set_iss(fx.firm.id, None, false).await?;
    let (_, issues) = issues_with(&fx, |_| {}).await?;
    assert!(issues.contains("alíquota de ISS"), "{issues}");
    Ok(())
}

/// The RPS date is the date of the service for the city, so only the current month can be issued, and
/// nothing from 2027 on.
#[laravel::test]
async fn other_months_2027_and_public_bodies_are_refused(app: Application) -> laravel::Result<()> {
    let mut fx = city_firm(&app, "homologacao").await?;
    app.travel_to("2027-01-05T15:00:00Z".parse::<Timestamp>()?);
    let (_, issues) = issues_with(&fx, |_| {}).await?;
    assert!(issues.contains("a partir de 01/01/2027"), "{issues}");
    assert!(issues.contains("não é o mês atual"), "{issues}");
    app.travel_to("2026-12-22T15:00:00Z".parse::<Timestamp>()?);
    fx.invoice_id = emit_test_invoice_with_opts(fx.firm.id, fx.admin.id, "2026-12-01", true).await?;
    let (_, issues) = issues_with(&fx, |_| {}).await?;
    assert!(issues.contains("compra governamental"), "{issues}");
    Ok(())
}

/// These codes speak of an RPS that may already be a note, or of a request that was not processed.
#[test]
fn codes_that_may_hide_a_note_are_never_refusals() {
    for code in [
        "215", "216", "217", "218", "338", "372", "373", "1110", "1106", "1304", "9999", "",
    ] {
        assert!(!is_issue_refusal(code) && !is_cancellation_refusal(code), "{code}");
    }
    assert!(is_issue_refusal("1206") && !is_cancellation_refusal("1206"));
    assert!(is_cancellation_refusal("1305") && !is_issue_refusal("1305"));
}
