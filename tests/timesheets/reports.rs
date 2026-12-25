use crate::common::members::member;
use laravel::crypt::{Cipher, Encrypted, Encrypter};
use laravel::db::query;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

use super::{
    DAY, Fixture, OLD_KEY, band_id, create_http_entry, direct_entry, direct_non_billable_entry, set_rate, setup,
};

#[laravel::test]
async fn billable_false_survives_the_form_handler_round_trip(app: Application) -> laravel::Result<()> {
    let f = setup().await?;
    app.post("/erp/horas")
        .acting_as(&f.collaborator)
        .form([
            ("legal_case_id", f.legal_case.id.to_string()),
            ("worked_on", DAY.to_string()),
            ("duration", "45".to_string()),
            ("description", "Atividade interna não faturável".to_string()),
            ("billable", "false".to_string()),
        ])
        .await
        .assert_redirect();
    let billable: bool =
        query!("SELECT billable FROM time_entries WHERE firm_id = {f.firm.id} ORDER BY id DESC LIMIT 1")
            .scalar()
            .await?
            .expect("created time entry");
    assert!(!billable);
    Ok(())
}

#[laravel::test]
async fn non_administrator_props_omit_every_rate_and_amount_field(app: Application) -> laravel::Result<()> {
    let f = setup().await?;
    set_rate(f.firm.id, f.collaborator.id, 40_000).await?;
    let today = laravel::now().in_tz("America/Sao_Paulo")?.date().to_string();
    create_http_entry(&app, &f.collaborator, f.legal_case.id, &today, "60")
        .await
        .assert_redirect();
    let response = app.get("/erp/horas").acting_as(&f.collaborator).await;
    let props = response.assert_ok().assert_inertia().prop("entries.0").unwrap().clone();
    assert!(props.get("rate_cents").is_none());
    assert!(props.get("amount_cents").is_none());
    assert!(props.get("band_code").is_none());
    Ok(())
}

#[laravel::test]
async fn only_administrators_manage_rate_bands_and_member_rates(app: Application) -> laravel::Result<()> {
    let f = setup().await?;
    app.get("/erp/horas/tarifas")
        .acting_as(&f.autonomous)
        .await
        .assert_status(403);
    app.get("/erp/horas/tarifas")
        .acting_as(&f.admin)
        .await
        .assert_ok()
        .assert_inertia();
    app.post("/erp/horas/tarifas/faixas")
        .acting_as(&f.autonomous)
        .json(json!({"code":"consultor","name":"Consultor"}))
        .await
        .assert_status(403);
    app.post("/erp/horas/tarifas/faixas")
        .acting_as(&f.admin)
        .json(json!({"code":"consultor","name":"Consultor"}))
        .await
        .assert_redirect();
    let band = query!("SELECT id FROM rate_bands WHERE firm_id = {f.firm.id} AND code = 'consultor'")
        .scalar::<i64>()
        .await?
        .unwrap();
    app.post("/erp/horas/tarifas/faixas")
        .acting_as(&f.admin)
        .json(json!({"rate_band_id":band,"name":"Consultoria"}))
        .await
        .assert_redirect();
    app.assert_database_has(
        "rate_bands",
        json!({"id":band,"firm_id":f.firm.id,"name":"Consultoria"}),
    )
    .await;
    Ok(())
}

async fn seed_rates_and_fee(f: &Fixture) -> laravel::Result<(i64, i64)> {
    let admin_member = member(f.firm.id, f.admin.id).await?;
    let collaborator_member = member(f.firm.id, f.collaborator.id).await?;
    let junior_band = band_id(f.firm.id, "associado_junior").await?;
    query!(
        "UPDATE firm_user SET default_hourly_rate_cents = 35_000 WHERE firm_id = {f.firm.id} AND id = {admin_member}"
    )
    .update()
    .await?;
    query!("UPDATE firm_user SET rate_band_id = {junior_band}, default_hourly_rate_cents = 20_000 WHERE firm_id = {f.firm.id} AND id = {collaborator_member}").update().await?;
    query!(
        "UPDATE legal_cases SET contracted_fee_cents = 100_000 WHERE firm_id = {f.firm.id} AND id = {f.legal_case.id}"
    )
    .update()
    .await?;
    Ok((admin_member, collaborator_member))
}

async fn seed_client_entries(f: &Fixture, admin_member: i64, collaborator_member: i64) -> laravel::Result<()> {
    direct_entry(
        f.firm.id,
        admin_member,
        f.legal_case.id,
        DAY,
        60,
        "Sensitive internal detail",
        "aprovado",
        Some(35_000),
        Some("associado_pleno"),
    )
    .await?;
    direct_entry(
        f.firm.id,
        collaborator_member,
        f.legal_case.id,
        DAY,
        60,
        "Another private detail",
        "aprovado",
        Some(20_000),
        Some("associado_junior"),
    )
    .await?;
    query!("INSERT INTO case_billing_configs (firm_id, legal_case_id, billing_mode, mask_rates) VALUES ({f.firm.id}, {f.legal_case.id}, 'por_hora', false)").insert().await?;
    Ok(())
}

async fn assert_unmasked_report(app: &Application, f: &Fixture, path: &str) {
    let unmasked = app.get(path).acting_as(&f.admin).await.assert_ok().assert_inertia();
    assert_eq!(
        unmasked.prop("report.lines.0.member_name").unwrap(),
        "Administrador Demo"
    );
    assert!(unmasked.prop("report.lines.0.rate_cents").unwrap().is_string());
    assert_eq!(
        unmasked.prop("report.lines.0.description").unwrap(),
        "Atividade jurídica"
    );
    assert_eq!(unmasked.prop("report.warning").unwrap(), false);
}

async fn assert_masked_modes(app: &Application, f: &Fixture, path: &str) -> laravel::Result<()> {
    for mode in ["fixo", "mensal", "blended"] {
        let blended: Option<i64> = if mode == "blended" { Some(25_000) } else { None };
        query!("UPDATE case_billing_configs SET billing_mode = {mode}, blended_rate_cents = {blended}, mask_rates = true WHERE firm_id = {f.firm.id} AND legal_case_id = {f.legal_case.id}").update().await?;
        let report = app.get(path).acting_as(&f.admin).await.assert_ok().assert_inertia();
        assert_eq!(report.prop("report.warning").unwrap(), false);
        assert!(report.prop("report.lines.0.member_name").unwrap().is_null());
        assert!(report.prop("report.lines.0.rate_cents").unwrap().is_null());
        assert!(report.prop("report.lines.0.amount_cents").unwrap().is_null());
        assert_eq!(report.prop("report.lines.0.band").unwrap().as_str().unwrap(), "");
        assert!(
            report
                .prop("report.lines.0.description")
                .unwrap()
                .as_str()
                .unwrap()
                .contains("Atividade jurídica")
        );
        if mode == "fixo" || mode == "mensal" {
            assert_eq!(report.prop("report.total_amount_cents").unwrap(), "100000");
        }
        if mode == "blended" {
            assert_eq!(report.prop("report.total_amount_cents").unwrap(), "55000");
        }
    }
    Ok(())
}

async fn assert_masked_hourly_and_csv(app: &Application, f: &Fixture, path: &str) -> laravel::Result<()> {
    query!("UPDATE case_billing_configs SET billing_mode = 'por_hora', blended_rate_cents = NULL, mask_rates = true WHERE firm_id = {f.firm.id} AND legal_case_id = {f.legal_case.id}").update().await?;
    let masked_hourly = app.get(path).acting_as(&f.admin).await.assert_ok().assert_inertia();
    assert_eq!(masked_hourly.prop("report.warning").unwrap(), true);
    assert_eq!(
        masked_hourly
            .prop("report.subtotals")
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert!(masked_hourly.prop("report.lines.0.member_name").unwrap().is_null());
    let config = app
        .get(format!("/erp/horas/processos/{}/configuracao", f.legal_case.id))
        .acting_as(&f.admin)
        .await
        .assert_ok()
        .assert_inertia();
    assert_eq!(config.prop("warning").unwrap(), true);
    let csv = app
        .get(format!(
            "/erp/horas/relatorio.csv?case_id={}&from={DAY}&until={DAY}",
            f.legal_case.id
        ))
        .acting_as(&f.admin)
        .await;
    csv.assert_ok().assert_download("relatorio-horas.csv");
    assert!(!csv.text().contains("Administrador Demo"));
    assert!(!csv.text().contains("Sensitive internal detail"));
    assert!(!csv.text().contains("Atenção"));
    let money = csv.text().lines().filter(|line| line.starts_with("\"Subtotal")).count();
    assert_eq!(money, 2);
    assert!(!csv.text().contains("000\""), "no amount in cents: {}", csv.text());
    Ok(())
}

#[laravel::test]
async fn client_report_masks_rates_names_and_internal_descriptions_in_all_modes(
    app: Application,
) -> laravel::Result<()> {
    let f = setup().await?;
    let (admin_member, collaborator_member) = seed_rates_and_fee(&f).await?;
    seed_client_entries(&f, admin_member, collaborator_member).await?;
    let path = format!(
        "/erp/horas/relatorio?case_id={}&from={DAY}&until={DAY}",
        f.legal_case.id
    );
    assert_unmasked_report(&app, &f, &path).await;
    assert_masked_modes(&app, &f, &path).await?;
    assert_masked_hourly_and_csv(&app, &f, &path).await?;
    Ok(())
}

async fn seed_billable_and_non_billable_entries(f: &Fixture) -> laravel::Result<()> {
    let member = member(f.firm.id, f.collaborator.id).await?;
    direct_entry(
        f.firm.id,
        member,
        f.legal_case.id,
        DAY,
        60,
        "Billable work",
        "aprovado",
        Some(35_000),
        Some("associado_pleno"),
    )
    .await?;
    direct_non_billable_entry(
        f.firm.id,
        member,
        f.legal_case.id,
        DAY,
        30,
        "aprovado",
        Some(35_000),
        Some("associado_pleno"),
    )
    .await?;
    direct_entry(
        f.firm.id,
        member,
        f.legal_case.id,
        DAY,
        90,
        "Submitted work",
        "enviado",
        None,
        None,
    )
    .await?;
    Ok(())
}

#[laravel::test]
async fn non_billable_entries_keep_hours_but_have_zero_amount_and_do_not_enter_totals(
    app: Application,
) -> laravel::Result<()> {
    let f = setup().await?;
    seed_billable_and_non_billable_entries(&f).await?;
    let path = format!(
        "/erp/horas/relatorio?case_id={}&from={DAY}&until={DAY}",
        f.legal_case.id
    );
    let report = app.get(&path).acting_as(&f.admin).await.assert_ok().assert_inertia();
    assert_eq!(report.prop("report.total_hours").unwrap(), "1:30");
    assert_eq!(report.prop("report.billable_hours").unwrap(), "1:00");
    assert_eq!(report.prop("report.non_billable_hours").unwrap(), "0:30");
    assert_eq!(report.prop("report.total_amount_cents").unwrap(), "35000");
    assert_eq!(report.prop("report.lines.1.billable").unwrap(), false);
    assert_eq!(report.prop("report.lines.1.amount_cents").unwrap(), "0");
    assert_eq!(report.prop("report.lines").unwrap().as_array().unwrap().len(), 2);
    let csv = app
        .get(format!(
            "/erp/horas/relatorio.csv?case_id={}&from={DAY}&until={DAY}",
            f.legal_case.id
        ))
        .acting_as(&f.admin)
        .await;
    csv.assert_ok();
    assert!(csv.text().contains("Não faturável"));
    assert!(csv.text().contains("Horas não faturáveis"));
    assert!(csv.text().contains(r#""350,00","0,00""#), "{}", csv.text());
    assert!(csv.text().ends_with(r#""Valor total","","","","","","","350,00""#));
    Ok(())
}

#[laravel::test]
async fn activity_metadata_contains_only_entry_id_and_status(app: Application) -> laravel::Result<()> {
    let f = setup().await?;
    create_http_entry(&app, &f.collaborator, f.legal_case.id, DAY, "42")
        .await
        .assert_redirect();
    let metadata: Value =
        query!("SELECT metadata FROM activity_log WHERE firm_id = {f.firm.id} AND action = 'time_entry.created'")
            .scalar()
            .await?
            .unwrap();
    assert_eq!(metadata["status"], "rascunho");
    assert!(metadata["id"].is_i64());
    assert_eq!(metadata.as_object().unwrap().len(), 2);
    assert!(metadata.get("description").is_none());
    assert!(metadata.get("minutes").is_none());
    assert!(metadata.get("amount").is_none());
    Ok(())
}

fn app_with_previous_key() -> Application {
    app::testing::configure()
        .with_env("APP_CIPHER", "AES-256-CBC")
        .with_env("APP_PREVIOUS_KEYS", OLD_KEY)
        .create()
}

#[laravel::test(app = app_with_previous_key)]
async fn descriptions_are_encrypted_at_rest_and_rotated(app: Application) -> laravel::Result<()> {
    let f = setup().await?;
    let member = member(f.firm.id, f.collaborator.id).await?;
    let prior = Encrypter::new(OLD_KEY, Cipher::Aes256Cbc)?.encrypt_string("rotation target")?;
    let id = query!("INSERT INTO time_entries (firm_id, membership_id, legal_case_id, worked_on, minutes, description) VALUES ({f.firm.id}, {member}, {f.legal_case.id}, {DAY}::date, 10, {prior}) RETURNING id")
        .scalar::<i64>().await?.unwrap();
    let raw: String = query!("SELECT description FROM time_entries WHERE firm_id = {f.firm.id} AND id = {id}")
        .scalar()
        .await?
        .unwrap();
    assert!(!raw.contains("rotation target"));
    app.command("sealed:rotate-keys").await.assert_successful();
    let encrypted: Encrypted<String> =
        query!("SELECT description FROM time_entries WHERE firm_id = {f.firm.id} AND id = {id}")
            .scalar()
            .await?
            .unwrap();
    assert!(!encrypted.uses_previous_key());
    assert_eq!(encrypted.as_str(), "rotation target");
    Ok(())
}
