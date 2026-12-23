use super::{date, fixture, issue_invoice, profile_update, set_regime};
use app::services::taxes::{self};
use laravel::db::query;
use laravel::testing::prelude::*;

#[laravel::test]
async fn lucro_real_is_manual_and_autonomous_lawyers_are_out_of_scope(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    set_regime(f.firm.id, "lucro_real", "competencia").await?;
    issue_invoice(&f, 1_000_000, "2027-06-01").await?;
    let manual = taxes::compute(f.firm.id, date(2027, 6, 1)).await?;
    assert_eq!(manual.regime, "lucro_real_manual");
    assert!(manual.lines.is_empty());
    assert_eq!(manual.gross_revenue_cents, 1_000_000);
    assert!(manual.warnings.contains(&"apuracao_manual".to_owned()));

    query!("UPDATE firms SET legal_form = 'autonomo_pf', tax_regime = 'carne_leao' WHERE id = {f.firm.id}")
        .update()
        .await?;
    assert!(taxes::compute(f.firm.id, date(2027, 6, 1)).await.is_err());
    let page = app
        .get("/erp/adm/impostos?month=2027-06")
        .acting_as(&f.admin)
        .await
        .assert_ok()
        .assert_inertia();
    assert_eq!(page.prop("fiscal.regime"), Some(&serde_json::Value::Null));
    app.post("/erp/adm/impostos/conferencias")
        .acting_as(&f.admin)
        .form([
            ("month", "2027-06".to_owned()),
            ("profile_revision", "1".to_owned()),
            ("computed_sha256", "0".repeat(64)),
        ])
        .await
        .assert_status(422);
    Ok(())
}

#[laravel::test]
async fn profile_saves_need_the_current_revision_and_valid_values(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    let current = taxes::profile(f.firm.id).await?;
    assert_eq!(current.revision, 1);
    let mut update = profile_update(&current);
    update.csll_bps = 250;
    assert_eq!(taxes::save_profile(f.firm.id, f.admin.id, 1, &update).await?, 2);
    // A second tab still holding revision 1 is refused and changes nothing.
    update.csll_bps = 300;
    assert!(taxes::save_profile(f.firm.id, f.admin.id, 1, &update).await.is_err());
    assert_eq!(taxes::profile(f.firm.id).await?.csll_bps, 250);
    // Out-of-range values are refused before anything is written.
    update.csll_bps = 10_001;
    assert!(taxes::save_profile(f.firm.id, f.admin.id, 2, &update).await.is_err());
    update.csll_bps = 250;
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

fn profile_form(revision: i64, csll: &str) -> Vec<(&'static str, String)> {
    vec![
        ("revision", revision.to_string()),
        ("simples_annex", "IV".to_owned()),
        ("rbt12_override_brl", String::new()),
        ("rbt12_override_month", String::new()),
        ("iss_fixed_per_professional_brl", "0,00".to_owned()),
        ("iss_professionals_count", "1".to_owned()),
        ("presumption_percent", "32".to_owned()),
        ("irpj_percent", "15".to_owned()),
        ("irpj_additional_percent", "10".to_owned()),
        ("irpj_additional_threshold_brl", "20.000,00".to_owned()),
        ("csll_percent", csll.to_owned()),
        ("das_due_day", "20".to_owned()),
        ("darf_due_day", "25".to_owned()),
        ("iss_due_day", "10".to_owned()),
    ]
}

#[laravel::test]
async fn profile_form_saves_and_a_stale_tab_is_a_409(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    app.post("/erp/adm/impostos/config")
        .acting_as(&f.admin)
        .form(profile_form(1, "2,5"))
        .await
        .assert_redirect();
    assert_eq!(taxes::profile(f.firm.id).await?.csll_bps, 250);
    app.post("/erp/adm/impostos/config")
        .acting_as(&f.admin)
        .form(profile_form(1, "3"))
        .await
        .assert_status(409);
    assert_eq!(taxes::profile(f.firm.id).await?.csll_bps, 250);
    app.post("/erp/adm/impostos/config")
        .acting_as(&f.colaborador)
        .form(profile_form(2, "3"))
        .await
        .assert_status(403);
    Ok(())
}
