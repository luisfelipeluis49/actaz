use super::{account, category, date, fixture, issue_invoice, line, profile_update, set_regime, settle};
use app::services::finance;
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
    // Unpaid June invoice (no cash settlement): from 2027 June is taxed by accrual, whatever the firm is set to
    // (Resolução CGSN 190/2026), and RBT12 for August reads accrual (`competencia`) revenue too.
    issue_invoice(&f, 1_000_000, "2027-06-01").await?;
    let june = taxes::compute(f.firm.id, date(2027, 6, 1)).await?;
    assert_eq!(
        (june.basis.as_str(), june.gross_revenue_cents),
        ("competencia", 1_000_000)
    );
    assert!(june.warnings.contains(&"simples_regime_caixa".to_owned()));
    let december = taxes::compute(f.firm.id, date(2026, 12, 1)).await?;
    assert_eq!((december.basis.as_str(), december.gross_revenue_cents), ("caixa", 0));
    let august = taxes::compute(f.firm.id, date(2027, 8, 1)).await?;
    assert!(august.warnings.contains(&"simples_regime_caixa".to_owned()));
    assert_eq!(august.rbt12.as_ref().map(|r| r.cents), Some(1_000_000));
    assert_eq!(august.rbt12.as_ref().map(|r| r.source.as_str()), Some("calculado"));

    set_regime(f.firm.id, "simples_nacional", "competencia").await?;
    let accrual = taxes::compute(f.firm.id, date(2027, 8, 1)).await?;
    assert!(!accrual.warnings.contains(&"simples_regime_caixa".to_owned()));
    Ok(())
}

/// Resolução CGSN 140/2018, art. 144-C: what was not received by 2026-12-31 is taxed in December 2026, so receiving it
/// in 2027 adds nothing. One invoice of R$ 10.000,00 kept IRRF of R$ 150,00 and had half of the rest paid in 2026; one of
/// R$ 2.000,00 was not paid.
#[laravel::test]
async fn what_was_not_received_in_2026_is_told_and_not_taxed_again(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    set_regime(f.firm.id, "lucro_presumido", "caixa").await?;
    let (_, title) = issue_invoice(&f, 1_000_000, "2026-12-01").await?;
    set_regime(f.firm.id, "simples_nacional", "caixa").await?;
    issue_invoice(&f, 200_000, "2026-11-01").await?;
    let bank = account(&f).await?;
    settle(&f, bank, title, 492_500, "2026-12-20").await?;
    settle(&f, bank, title, 100_000, "2027-04-15").await?;

    let april = taxes::compute(f.firm.id, date(2027, 4, 1)).await?;
    assert_eq!((april.gross_revenue_cents, april.not_calculated), (0, None));
    assert_notice(&app, &f, "2026-12", Some(("700000", true))).await;
    assert_notice(&app, &f, "2027-04", Some(("700000", true))).await;
    assert_notice(&app, &f, "2028-01", None).await;
    // The firm that already moved to accrual is still told: ActaZ does not keep the old setting.
    set_regime(f.firm.id, "simples_nacional", "competencia").await?;
    assert_notice(&app, &f, "2027-04", Some(("700000", false))).await;
    set_regime(f.firm.id, "lucro_presumido", "caixa").await?;
    assert_notice(&app, &f, "2027-04", None).await;
    Ok(())
}

/// Art. 144-C counts what came in up to 2026-12-31: money of that day is out, money of 2027-01-01 is in. A settlement
/// undone inside 2026 leaves its title open, and revenue of December 2026 without a title is added when received later.
#[laravel::test]
async fn the_cash_basis_ends_on_the_last_day_of_2026(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    set_regime(f.firm.id, "simples_nacional", "caixa").await?;
    let bank = account(&f).await?;
    let (_, last_day) = issue_invoice(&f, 100_000, "2026-12-01").await?;
    settle(&f, bank, last_day, 100_000, "2026-12-31").await?;
    let (_, next_day) = issue_invoice(&f, 200_000, "2026-12-01").await?;
    settle(&f, bank, next_day, 200_000, "2027-01-01").await?;
    let (_, undone) = issue_invoice(&f, 400_000, "2026-12-01").await?;
    settle(&f, bank, undone, 400_000, "2026-12-10").await?;
    undo_settlement(&f, undone, "2026-12-11").await?;
    receive_without_title(&f, bank, 800_000, "2027-01-05").await?;

    let december = taxes::compute(f.firm.id, date(2026, 12, 1)).await?;
    assert_eq!(
        (december.basis.as_str(), december.gross_revenue_cents),
        ("caixa", 100_000)
    );
    let january = taxes::compute(f.firm.id, date(2027, 1, 1)).await?;
    assert_eq!(
        (january.basis.as_str(), january.gross_revenue_cents),
        ("competencia", 0)
    );
    // 200_000 received in 2027, 400_000 still open and 800_000 without a title.
    assert_notice(&app, &f, "2027-01", Some(("1400000", true))).await;
    Ok(())
}

async fn undo_settlement(f: &super::Fixture, title_id: i64, reversed_on: &str) -> laravel::Result<()> {
    let settlement =
        query!("SELECT id FROM finance_title_settlements WHERE firm_id = {f.firm.id} AND title_id = {title_id}")
            .scalar::<i64>()
            .await?
            .expect("settlement");
    let membership = membership(f).await?;
    finance::undo_title_settlement(f.firm.id, settlement, membership, f.admin.id, reversed_on).await?;
    Ok(())
}

/// Revenue of December 2026 that has no title and came in on `occurred_on`.
async fn receive_without_title(
    f: &super::Fixture,
    account_id: i64,
    cents: i64,
    occurred_on: &str,
) -> laravel::Result<()> {
    let entry = finance::NewEntry {
        account_id,
        category_id: category(f.firm.id, "honorarios_contratuais").await?,
        amount_cents: cents,
        direction: "entrada",
        occurred_on,
        competence_month: "2026-12-01",
        description: "Honorários sem título",
        contact_id: None,
        legal_case_id: None,
        created_by: membership(f).await?,
        audit_user_id: f.admin.id,
    };
    finance::create_entry(f.firm.id, entry).await?;
    Ok(())
}

async fn membership(f: &super::Fixture) -> laravel::Result<i64> {
    Ok(
        query!("SELECT id FROM firm_user WHERE firm_id = {f.firm.id} AND user_id = {f.admin.id}")
            .scalar::<i64>()
            .await?
            .expect("membership"),
    )
}

async fn assert_notice(app: &Application, f: &super::Fixture, month: &str, expected: Option<(&str, bool)>) {
    let page = app
        .get(&format!("/erp/adm/impostos?month={month}"))
        .acting_as(&f.admin)
        .await
        .assert_ok()
        .assert_inertia();
    let cents = page.prop("unreceived_2026.cents").and_then(|v| v.as_str());
    let cash = page.prop("unreceived_2026.cash_basis").and_then(|v| v.as_bool());
    let due = page.prop("unreceived_2026.das_due_on").and_then(|v| v.as_str());
    assert_eq!(cents.zip(cash), expected, "{month}");
    assert_eq!(due, expected.map(|_| "2027-01-20"), "{month}");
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
