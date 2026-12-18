use super::{date, fixture, issue_invoice, line, profile_update, set_regime};
use app::services::taxes::{self};
use laravel::db::query;
use laravel::testing::prelude::*;

#[laravel::test]
async fn simples_uses_the_computed_proportional_or_overridden_rbt12(_: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    set_regime(f.firm.id, "simples_nacional", "competencia").await?;
    issue_invoice(&f, 1_000_000, "2026-10-01").await?;

    // No history: RBT12 = the month's revenue × 12 = R$ 120.000,00 → 1ª faixa, Anexo IV 4,5 % → R$ 450,00.
    let proportional = taxes::compute(f.firm.id, date(2026, 10, 1)).await?;
    assert_eq!(
        proportional.rbt12.as_ref().map(|r| r.source.as_str()),
        Some("proporcional")
    );
    assert_eq!(proportional.rbt12.as_ref().map(|r| r.cents), Some(12_000_000));
    assert_eq!(line(&proportional, "das").estimated_cents, 45_000);
    assert_eq!(proportional.credits.irrf_cents, 0, "no credits inside the Simples");
    assert!(proportional.warnings.contains(&"cpp_fora_do_das".to_owned()));

    // An override applies only to the month it names: R$ 300.000,00 → 6,3 % → R$ 630,00 in October.
    let current = taxes::profile(f.firm.id).await?;
    let mut update = profile_update(&current);
    update.rbt12_override_cents = Some(30_000_000);
    update.rbt12_override_month = Some("2026-10-01".to_owned());
    taxes::save_profile(f.firm.id, f.admin.id, current.revision, &update).await?;
    let overridden = taxes::compute(f.firm.id, date(2026, 10, 1)).await?;
    assert_eq!(overridden.rbt12.as_ref().map(|r| r.source.as_str()), Some("informado"));
    assert_eq!(line(&overridden, "das").estimated_cents, 63_000);
    assert_eq!(overridden.simples.as_ref().map(|s| s.effective_ppm), Some(63_000));
    let november = taxes::compute(f.firm.id, date(2026, 11, 1)).await?;
    assert_ne!(november.rbt12.as_ref().map(|r| r.source.as_str()), Some("informado"));

    // With history, RBT12 is computed from the previous 12 months: October's R$ 10.000,00.
    let december = taxes::compute(f.firm.id, date(2026, 12, 1)).await?;
    assert_eq!(december.rbt12.as_ref().map(|r| r.cents), Some(1_000_000));
    assert_eq!(december.rbt12.as_ref().map(|r| r.source.as_str()), Some("calculado"));
    assert!(december.warnings.contains(&"rbt12_historico_curto".to_owned()));
    Ok(())
}

#[laravel::test]
async fn lucro_real_is_manual_and_autonomous_lawyers_are_out_of_scope(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    set_regime(f.firm.id, "lucro_real", "competencia").await?;
    issue_invoice(&f, 1_000_000, "2026-10-01").await?;
    let manual = taxes::compute(f.firm.id, date(2026, 10, 1)).await?;
    assert_eq!(manual.regime, "lucro_real_manual");
    assert!(manual.lines.is_empty());
    assert_eq!(manual.gross_revenue_cents, 1_000_000);
    assert!(manual.warnings.contains(&"apuracao_manual".to_owned()));

    query!("UPDATE firms SET legal_form = 'autonomo_pf', tax_regime = 'carne_leao' WHERE id = {f.firm.id}")
        .update()
        .await?;
    assert!(taxes::compute(f.firm.id, date(2026, 10, 1)).await.is_err());
    let page = app
        .get("/erp/adm/impostos?month=2026-10")
        .acting_as(&f.admin)
        .await
        .assert_ok()
        .assert_inertia();
    assert_eq!(page.prop("fiscal.regime"), Some(&serde_json::Value::Null));
    app.post("/erp/adm/impostos/conferencias")
        .acting_as(&f.admin)
        .form([
            ("month", "2026-10".to_owned()),
            ("profile_revision", "1".to_owned()),
            ("computed_sha256", "0".repeat(64)),
        ])
        .await
        .assert_status(422);
    Ok(())
}

#[laravel::test]
async fn profile_saves_need_the_current_revision_and_valid_values(_: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    let current = taxes::profile(f.firm.id).await?;
    assert_eq!(current.revision, 1);
    let mut update = profile_update(&current);
    update.iss_rate_bps = 250;
    assert_eq!(taxes::save_profile(f.firm.id, f.admin.id, 1, &update).await?, 2);
    // A second tab still holding revision 1 is refused and changes nothing.
    update.iss_rate_bps = 300;
    assert!(taxes::save_profile(f.firm.id, f.admin.id, 1, &update).await.is_err());
    assert_eq!(taxes::profile(f.firm.id).await?.iss_rate_bps, 250);
    // Out-of-range values are refused before anything is written.
    update.iss_rate_bps = 900;
    assert!(taxes::save_profile(f.firm.id, f.admin.id, 2, &update).await.is_err());
    update.iss_rate_bps = 250;
    update.das_due_day = 32;
    assert!(taxes::save_profile(f.firm.id, f.admin.id, 2, &update).await.is_err());
    update.das_due_day = 20;
    update.rbt12_override_cents = Some(100);
    assert!(
        taxes::save_profile(f.firm.id, f.admin.id, 2, &update).await.is_err(),
        "an override needs its month"
    );
    // Every firm has exactly one profile row.
    let count = query!("SELECT COUNT(*) FROM firm_tax_profiles WHERE firm_id = {f.firm.id}")
        .scalar::<i64>()
        .await?;
    assert_eq!(count, Some(1));
    Ok(())
}

#[laravel::test]
async fn profile_form_saves_and_a_stale_tab_is_a_409(app: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    let form = |revision: i64, iss: &str| -> Vec<(&'static str, String)> {
        vec![
            ("revision", revision.to_string()),
            ("simples_annex", "IV".to_owned()),
            ("rbt12_override_brl", String::new()),
            ("rbt12_override_month", String::new()),
            ("iss_mode", "aliquota".to_owned()),
            ("iss_rate_percent", iss.to_owned()),
            ("iss_fixed_per_professional_brl", "0,00".to_owned()),
            ("iss_professionals_count", "1".to_owned()),
            ("presumption_percent", "32".to_owned()),
            ("irpj_percent", "15".to_owned()),
            ("irpj_additional_percent", "10".to_owned()),
            ("irpj_additional_threshold_brl", "20.000,00".to_owned()),
            ("csll_percent", "9".to_owned()),
            ("pis_percent", "0,65".to_owned()),
            ("cofins_percent", "3".to_owned()),
            ("das_due_day", "20".to_owned()),
            ("darf_due_day", "25".to_owned()),
            ("iss_due_day", "10".to_owned()),
            ("pessoa_juridica_irrf_percent", "1,5".to_owned()),
            ("pessoa_juridica_csrf_percent", "4,65".to_owned()),
            ("pessoa_juridica_iss_retido", "false".to_owned()),
            ("pessoa_fisica_irrf_percent", "0".to_owned()),
            ("pessoa_fisica_csrf_percent", "0".to_owned()),
            ("pessoa_fisica_iss_retido", "false".to_owned()),
            ("orgao_publico_irrf_percent", "1,5".to_owned()),
            ("orgao_publico_csrf_percent", "4,65".to_owned()),
            ("orgao_publico_iss_retido", "false".to_owned()),
        ]
    };
    app.post("/erp/adm/impostos/config")
        .acting_as(&f.admin)
        .form(form(1, "2,5"))
        .await
        .assert_redirect();
    assert_eq!(taxes::profile(f.firm.id).await?.iss_rate_bps, 250);
    app.post("/erp/adm/impostos/config")
        .acting_as(&f.admin)
        .form(form(1, "3"))
        .await
        .assert_status(409);
    assert_eq!(taxes::profile(f.firm.id).await?.iss_rate_bps, 250);
    app.post("/erp/adm/impostos/config")
        .acting_as(&f.colaborador)
        .form(form(2, "3"))
        .await
        .assert_status(403);
    Ok(())
}
