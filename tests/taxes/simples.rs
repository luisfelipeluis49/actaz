use super::{date, fixture, issue_invoice, line, profile_update, set_regime};
use app::services::taxes::{self};
use laravel::db::query;
use laravel::testing::prelude::*;

#[laravel::test]
async fn simples_uses_the_computed_proportional_or_overridden_rbt12(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    set_regime(f.firm.id, "simples_nacional", "competencia").await?;
    issue_invoice(&f, 1_000_000, "2027-06-01").await?;

    // No history: RBT12 = the month's revenue × 12 = R$ 120.000,00 → 1ª faixa, Anexo IV 4,5 % → R$ 450,00.
    let proportional = taxes::compute(f.firm.id, date(2027, 6, 1)).await?;
    assert_eq!(
        proportional.rbt12.as_ref().map(|r| r.source.as_str()),
        Some("proporcional")
    );
    assert_eq!(proportional.rbt12.as_ref().map(|r| r.cents), Some(12_000_000));
    assert_eq!(line(&proportional, "das").estimated_cents, 45_000);
    assert_eq!(proportional.credits.irrf_cents, 0, "no credits inside the Simples");
    assert!(proportional.warnings.contains(&"cpp_fora_do_das".to_owned()));

    // An override applies only to the month it names: R$ 300.000,00 → 6,3 % → R$ 630,00 in June.
    let current = taxes::profile(f.firm.id).await?;
    let mut update = profile_update(&current);
    update.rbt12_override_cents = Some(30_000_000);
    update.rbt12_override_month = Some("2027-06-01".to_owned());
    taxes::save_profile(f.firm.id, f.admin.id, current.revision, &update).await?;
    let overridden = taxes::compute(f.firm.id, date(2027, 6, 1)).await?;
    assert_eq!(overridden.rbt12.as_ref().map(|r| r.source.as_str()), Some("informado"));
    assert_eq!(line(&overridden, "das").estimated_cents, 63_000);
    assert_eq!(overridden.simples.as_ref().map(|s| s.effective_ppm), Some(63_000));
    let july = taxes::compute(f.firm.id, date(2027, 7, 1)).await?;
    assert_ne!(july.rbt12.as_ref().map(|r| r.source.as_str()), Some("informado"));

    // June enters the 12 months of August, not those of July, the month right after it.
    assert_eq!(july.rbt12.as_ref().map(|r| r.cents), Some(0));
    let august = taxes::compute(f.firm.id, date(2027, 8, 1)).await?;
    assert_eq!(august.rbt12.as_ref().map(|r| r.cents), Some(1_000_000));
    assert_eq!(august.rbt12.as_ref().map(|r| r.source.as_str()), Some("calculado"));
    assert!(august.warnings.contains(&"rbt12_historico_curto".to_owned()));
    Ok(())
}

#[laravel::test]
async fn cbs_and_ibs_stay_in_the_das_only_for_option_one(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    set_regime(f.firm.id, "simples_nacional", "competencia").await?;
    issue_invoice(&f, 1_000_000, "2027-06-01").await?;
    for (option, not_calculated, warned, csv_note) in [
        (Some("1"), None, false, "DAS (Simples Nacional)"),
        (None, None, true, "DAS (Simples Nacional)"),
        (Some("2"), Some("simples_ibs_fora_do_das"), false, "opção 2"),
        (Some("3"), Some("simples_ibscbs_fora_do_das"), false, "opção 3"),
    ] {
        query!("UPDATE firm_nfse_settings SET reg_ap_ibscbs_sn = {option} WHERE firm_id = {f.firm.id}")
            .update()
            .await?;
        let june = taxes::compute(f.firm.id, date(2027, 6, 1)).await?;
        assert_eq!(june.not_calculated.as_deref(), not_calculated, "{option:?}");
        assert_eq!(june.lines.is_empty(), not_calculated.is_some(), "{option:?}");
        assert_eq!(
            june.warnings.contains(&"simples_opcao_nao_informada".to_owned()),
            warned,
            "{option:?}"
        );
        assert_eq!(june.gross_revenue_cents, 1_000_000, "the revenue is still shown");
        assert_simples_http_and_csv(&app, &f, option, not_calculated, csv_note).await?;
    }
    Ok(())
}

async fn assert_simples_http_and_csv(
    app: &Application,
    f: &super::Fixture,
    option: Option<&str>,
    not_calculated: Option<&str>,
    csv_note: &str,
) -> laravel::Result<()> {
    let page = app
        .get("/erp/adm/impostos?month=2027-06")
        .acting_as(&f.admin)
        .await
        .assert_ok()
        .assert_inertia();
    assert_eq!(page.prop("fiscal.reg_ap_ibscbs_sn").and_then(|v| v.as_str()), option);
    assert_eq!(
        page.prop("can_confirm"),
        Some(&serde_json::Value::Bool(not_calculated.is_none()))
    );
    let config = app
        .get("/erp/adm/impostos/config")
        .acting_as(&f.admin)
        .await
        .assert_ok()
        .assert_inertia();
    assert_eq!(config.prop("fiscal.reg_ap_ibscbs_sn").and_then(|v| v.as_str()), option);
    let (csv, _) = taxes::month_csv(f.firm.id, date(2027, 6, 1)).await?;
    assert!(csv.contains(csv_note), "{option:?}: {csv}");
    Ok(())
}

#[laravel::test]
async fn cash_basis_in_simples_warns_that_2027_requires_accrual(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    set_regime(f.firm.id, "simples_nacional", "caixa").await?;
    // Unpaid June invoice (no cash settlement): RBT12 for August still reads accrual (`competencia`) revenue.
    issue_invoice(&f, 1_000_000, "2027-06-01").await?;
    let august = taxes::compute(f.firm.id, date(2027, 8, 1)).await?;
    assert!(august.warnings.contains(&"simples_regime_caixa".to_owned()));
    assert_eq!(august.rbt12.as_ref().map(|r| r.cents), Some(1_000_000));
    assert_eq!(august.rbt12.as_ref().map(|r| r.source.as_str()), Some("calculado"));

    set_regime(f.firm.id, "simples_nacional", "competencia").await?;
    let accrual = taxes::compute(f.firm.id, date(2027, 8, 1)).await?;
    assert!(!accrual.warnings.contains(&"simples_regime_caixa".to_owned()));
    Ok(())
}

#[laravel::test]
async fn the_sublimit_and_the_limit_have_their_own_warning(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    set_regime(f.firm.id, "simples_nacional", "competencia").await?;
    for (rbt12_cents, expected) in [
        (360_000_000, None),
        (360_000_001, Some("acima_sublimite_simples")),
        (480_000_001, Some("acima_limite_simples")),
    ] {
        let current = taxes::profile(f.firm.id).await?;
        let mut update = profile_update(&current);
        update.rbt12_override_cents = Some(rbt12_cents);
        update.rbt12_override_month = Some("2027-06-01".to_owned());
        taxes::save_profile(f.firm.id, f.admin.id, current.revision, &update).await?;
        let june = taxes::compute(f.firm.id, date(2027, 6, 1)).await?;
        let shown: Vec<_> = june.warnings.iter().filter(|code| code.starts_with("acima_")).collect();
        assert_eq!(shown, expected.iter().collect::<Vec<_>>(), "{rbt12_cents}");
    }
    Ok(())
}
