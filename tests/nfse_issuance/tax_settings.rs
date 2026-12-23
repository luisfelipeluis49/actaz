//! The firm's tax answers for layout 1.02: who confirms the reduction, what the log keeps, and what is refused
//! (#459, ADR 0086).

use app::services::nfse::{self, UpdateNfseSettingsInput};
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

use super::fixtures::national_settings;
use super::lifecycle_and_http::{NfseFixture, seeded_firm_and_admin, setup_sao_paulo_simples_firm_and_emitted_invoice};
use super::recheck_high::create_non_admin_member;

const SETTINGS: &str = "/erp/financeiro/faturamento/nfse/configuracoes";

fn reduced(confirm: bool) -> UpdateNfseSettingsInput {
    let mut settings = national_settings();
    settings.ibscbs_cst = Some("200".to_owned());
    settings.ibscbs_c_class_trib = Some("200052".to_owned());
    settings.tax_rules.confirm_ibscbs_reduction = confirm;
    settings
}

async fn confirmation(firm_id: i64) -> laravel::Result<(Option<String>, Option<i64>)> {
    Ok(db::query!(
        "SELECT ibscbs_reduction_confirmed_at::text, ibscbs_reduction_confirmed_by
         FROM firm_nfse_settings WHERE firm_id = {firm_id}"
    )
    .select_one_as::<(Option<String>, Option<i64>)>()
    .await?
    .expect("settings"))
}

async fn last_log(firm_id: i64) -> laravel::Result<Value> {
    let raw = db::query!(
        "SELECT metadata::text FROM activity_log
         WHERE firm_id = {firm_id} AND action = 'finance.nfse.settings_updated' ORDER BY id DESC LIMIT 1"
    )
    .scalar::<String>()
    .await?
    .expect("log");
    Ok(serde_json::from_str(&raw)?)
}

#[laravel::test]
async fn the_reduction_needs_a_confirmation_that_stays_until_the_codes_change(
    _app: Application,
) -> laravel::Result<()> {
    let (firm, admin) = seeded_firm_and_admin().await?;
    assert!(nfse::save_settings(&firm, &admin, reduced(false)).await.is_err());

    let saved = nfse::save_settings(&firm, &admin, reduced(true)).await?;
    assert!(saved.tax_rules.ibscbs_reduction_confirmed_at.is_some());
    let first = confirmation(firm.id).await?;
    assert_eq!(first.1, Some(admin.id));
    assert_eq!(last_log(firm.id).await?["ibscbs_reduction_confirmed"], json!(true));

    nfse::save_settings(&firm, &admin, reduced(false)).await?;
    assert_eq!(confirmation(firm.id).await?, first);

    nfse::save_settings(&firm, &admin, national_settings()).await?;
    assert_eq!(confirmation(firm.id).await?, (None, None));
    let log = last_log(firm.id).await?;
    assert_eq!(
        log["tax_changes"],
        json!({ "ibscbs_cst": ["200", "000"], "ibscbs_c_class_trib": ["200052", "000001"] })
    );
    assert!(nfse::save_settings(&firm, &admin, reduced(false)).await.is_err());
    Ok(())
}

#[laravel::test]
async fn codes_stored_before_the_rule_stay_until_the_firm_changes_them(_app: Application) -> laravel::Result<()> {
    let (firm, admin) = seeded_firm_and_admin().await?;
    nfse::save_settings(&firm, &admin, national_settings()).await?;
    db::query!(
        "UPDATE firm_nfse_settings SET ibscbs_cst = '200', ibscbs_c_class_trib = '200028' WHERE firm_id = {firm.id}"
    )
    .update()
    .await?;
    nfse::save_settings(&firm, &admin, with_class("200028")).await?;
    assert!(nfse::save_settings(&firm, &admin, with_class("200029")).await.is_err());
    Ok(())
}

fn with_class(class: &str) -> UpdateNfseSettingsInput {
    let mut settings = national_settings();
    settings.ibscbs_cst = Some("200".to_owned());
    settings.ibscbs_c_class_trib = Some(class.to_owned());
    settings
}

fn body(changes: Value) -> Value {
    let mut body = json!({
        "enabled": true, "environment": "homologacao", "confirm_production": false,
        "cnpj": "11222333000181", "municipality_ibge": "4106902", "municipality_convenio": "emissor_nacional",
        "op_simp_nac": "1", "reg_esp_trib": "0", "national_service_code": "171401", "dps_series": "00001",
        "ibscbs_c_ind_op": "100301", "ibscbs_cst": "000", "ibscbs_c_class_trib": "000001",
        "own_pis_rate_percent": "0.65", "own_cofins_rate_percent": "3.00", "own_tax_base": "tema_118",
        "approx_federal_percent": "13.45", "approx_state_percent": "0", "approx_city_percent": "2.00",
        "approx_source": "Tabela do contador", "approx_source_date": "2026-12-01"
    });
    let fields = body.as_object_mut().expect("object");
    fields.extend(changes.as_object().expect("object").clone());
    body
}

/// The field the message belongs to, and the change that is wrong.
fn wrong_answers() -> Vec<(&'static str, Value)> {
    vec![
        (
            "confirm_ibscbs_reduction",
            json!({ "ibscbs_cst": "200", "ibscbs_c_class_trib": "200052" }),
        ),
        (
            "ibscbs_c_class_trib",
            json!({ "ibscbs_cst": "200", "ibscbs_c_class_trib": "200028" }),
        ),
        ("own_tax_base", json!({ "own_tax_base": "outra" })),
        ("reg_ap_ibscbs_sn", json!({ "reg_ap_ibscbs_sn": "4" })),
        (
            "reg_esp_trib",
            json!({ "op_simp_nac": "3", "reg_ap_trib_sn": "1", "reg_esp_trib": "6" }),
        ),
        (
            "simples_effective_rate_month",
            json!({ "simples_effective_rate_percent": "6.00" }),
        ),
        (
            "simples_effective_rate_month",
            json!({ "simples_effective_rate_percent": "6.00", "simples_effective_rate_month": "2026-13" }),
        ),
        (
            "simples_effective_rate_percent",
            json!({ "simples_effective_rate_month": "2026-12" }),
        ),
        (
            "simples_effective_rate_percent",
            json!({ "simples_effective_rate_percent": "100", "simples_effective_rate_month": "2026-12" }),
        ),
        ("approx_federal_percent", json!({ "approx_federal_percent": "0" })),
        ("approx_federal_percent", json!({ "approx_federal_percent": "99" })),
        ("approx_state_percent", json!({ "approx_state_percent": "" })),
        ("approx_source", json!({ "approx_source": " " })),
        ("approx_source_date", json!({ "approx_source_date": "2999-01-01" })),
    ]
}

#[laravel::test]
async fn the_form_stores_complete_answers_and_names_the_field_that_is_wrong(app: Application) -> laravel::Result<()> {
    let fx: NfseFixture = setup_sao_paulo_simples_firm_and_emitted_invoice().await?;
    app.patch(SETTINGS)
        .acting_as(&fx.admin)
        .json(body(json!({})))
        .await
        .assert_redirect();
    let rules = nfse::get_settings(fx.firm.id).await?.tax_rules;
    assert_eq!(
        (rules.approx_federal_bps, rules.approx_state_bps, rules.approx_city_bps),
        (Some(1_345), Some(0), Some(200))
    );
    assert_eq!(rules.own_tax_base, Some(nfse::OwnTaxBase::Tema118));

    for (field, change) in wrong_answers() {
        app.patch(SETTINGS)
            .acting_as(&fx.admin)
            .json(body(change))
            .await
            .assert_invalid(&[field]);
    }
    Ok(())
}

#[laravel::test]
async fn only_an_administrator_changes_the_tax_answers(app: Application) -> laravel::Result<()> {
    let fx = setup_sao_paulo_simples_firm_and_emitted_invoice().await?;
    let before = nfse::get_settings(fx.firm.id).await?.tax_rules;
    let colleague = create_non_admin_member(fx.firm.id).await?;
    app.patch(SETTINGS)
        .acting_as(&colleague)
        .json(body(json!({})))
        .await
        .assert_status(403);
    assert_eq!(nfse::get_settings(fx.firm.id).await?.tax_rules, before);
    Ok(())
}

#[laravel::test]
async fn removing_a_member_forgets_who_confirmed_and_keeps_when(_app: Application) -> laravel::Result<()> {
    let (firm, admin) = seeded_firm_and_admin().await?;
    nfse::save_settings(&firm, &admin, reduced(true)).await?;
    let (at, _) = confirmation(firm.id).await?;
    let admin_id = admin.id;
    let firm_id = firm.id;
    db::transaction(async |tx| {
        tx.query("SELECT set_config('actaz.erasure', 'on', true)")
            .statement()
            .await?;
        nfse::pseudonymize_member_in(firm_id, admin_id, "removed-member").await
    })
    .await?;
    assert_eq!(confirmation(firm.id).await?, (at, None));
    Ok(())
}

#[laravel::test]
async fn an_issued_invoice_never_changes_its_iss_rate(_app: Application) -> laravel::Result<()> {
    let fx = setup_sao_paulo_simples_firm_and_emitted_invoice().await?;
    let changed = db::query!("UPDATE invoices SET iss_rate_bps = 500 WHERE id = {fx.invoice_id}")
        .update()
        .await;
    assert!(changed.is_err());
    Ok(())
}
