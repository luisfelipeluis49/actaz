use super::{account, date, fixture, issue_invoice, issue_old_invoice, line, profile_update, set_regime, settle};
use app::services::nfse::TaxStartOverride;
use app::services::taxes::{self, TaxComputation};
use laravel::db::query;
use laravel::testing::prelude::*;

/// Estimate, credit and net amount of one tax.
fn amounts(computation: &TaxComputation, tribute: &str) -> (i64, i64, i64) {
    let line = line(computation, tribute);
    (line.estimated_cents, line.credit_cents, line.net_due_cents)
}

fn has(computation: &TaxComputation, warning: &str) -> bool {
    computation.warnings.iter().any(|code| code == warning)
}

/// An invoice of R$ 10.000,00 to a company that withholds everything: R$ 9.282,63 is received.
#[laravel::test]
async fn a_month_has_the_taxes_of_2027_less_what_clients_withheld(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    set_regime(f.firm.id, "lucro_presumido", "caixa").await?;
    query!("UPDATE firms SET iss_withheld = TRUE WHERE id = {f.firm.id}")
        .update()
        .await?;
    let (_, title) = issue_invoice(&f, 1_000_000, "2027-06-01").await?;
    let bank = account(&f).await?;
    settle(&f, bank, title, 928_263, "2027-06-15").await?;

    let june = taxes::compute(f.firm.id, date(2027, 6, 1)).await?;
    assert_eq!(
        (june.regime.as_str(), june.basis.as_str()),
        ("lucro_presumido", "caixa")
    );
    assert_eq!(
        june.gross_revenue_cents, 1_000_000,
        "the cash plus the withheld amounts"
    );
    assert_june_2027_lines_and_totals(&june);
    // 25/07, 31/07 and 10/07 of 2027 fall on a weekend.
    let due = |tribute| line(&june, tribute).due_on.clone().expect("due date");
    assert_eq!(
        [due("irpj"), due("cbs"), due("iss")],
        ["2027-07-23", "2027-07-30", "2027-07-09"]
    );
    assert!(has(&june, "cbs_ibs_sem_creditos") && has(&june, "irpj_csll_base"));
    assert!(!has(&june, "presuncao_majorada") && !has(&june, "retencao_nao_calculada"));
    Ok(())
}

fn assert_june_2027_lines_and_totals(june: &TaxComputation) {
    // Base of 32% = R$ 3.200,00. The rest is the split of the note: 9.347,32 + 646,46 + 6,22.
    let expected = [
        ("irpj", (48_000, 15_000, 33_000)),
        ("irpj_adicional", (0, 0, 0)),
        ("csll", (28_800, 10_000, 18_800)),
        ("cbs", (64_646, 0, 64_646)),
        ("ibs", (622, 0, 622)),
        ("iss", (46_737, 46_737, 0)),
    ];
    assert_eq!(june.lines.len(), expected.len());
    for (tribute, cents) in expected {
        assert_eq!(amounts(june, tribute), cents, "{tribute}");
    }
    assert_eq!(
        (line(june, "cbs").base_cents, line(june, "iss").base_cents),
        (887_995, 934_732)
    );
    assert_eq!((line(june, "cbs").rate_ppm, line(june, "ibs").rate_ppm), (72_800, 700));
    assert_eq!(
        (june.estimated_cents, june.credits_applied_cents, june.net_due_cents),
        (188_805, 71_737, 117_068)
    );
}

/// LC 214/2025, art. 10, and LC 116/2003, art. 1: the service counts, not the payment. The ISS that the client withheld
/// belongs to the same month as the ISS itself.
#[laravel::test]
async fn cbs_ibs_and_iss_follow_the_service_even_when_income_follows_the_cash(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    set_regime(f.firm.id, "lucro_presumido", "caixa").await?;
    query!("UPDATE firms SET iss_withheld = TRUE WHERE id = {f.firm.id}")
        .update()
        .await?;
    let (_, title) = issue_invoice(&f, 1_000_000, "2027-06-01").await?;
    let bank = account(&f).await?;
    settle(&f, bank, title, 928_263, "2027-07-15").await?;
    let june = taxes::compute(f.firm.id, date(2027, 6, 1)).await?;
    let july = taxes::compute(f.firm.id, date(2027, 7, 1)).await?;
    for (month, cbs, irpj, iss) in [(&june, 64_646, 0, 46_737), (&july, 0, 48_000, 0)] {
        assert_eq!(amounts(month, "cbs").0, cbs, "{}", month.period);
        assert_eq!(amounts(month, "irpj").0, irpj, "{}", month.period);
        assert_eq!(amounts(month, "iss"), (iss, iss, 0), "{}", month.period);
        assert_eq!(line(month, "iss").excess_credit_cents, 0, "{}", month.period);
    }
    // The page says which amount each tax follows.
    assert_eq!((june.gross_revenue_cents, june.services_cents), (0, Some(1_000_000)));
    assert_eq!((july.gross_revenue_cents, july.services_cents), (1_000_000, Some(0)));
    let basis = |tribute| june.basis_of(line(&june, tribute));
    assert_eq!(
        [basis("irpj"), basis("cbs"), basis("iss")],
        ["caixa", "competencia", "competencia"]
    );
    set_regime(f.firm.id, "lucro_presumido", "competencia").await?;
    let accrual = taxes::compute(f.firm.id, date(2027, 6, 1)).await?;
    assert_eq!(accrual.services_cents, None, "one basis for every tax");
    Ok(())
}

/// The firm answers once, on the invoicing page, that it pays ISS per professional.
#[laravel::test]
async fn a_fixed_iss_leaves_the_fee_to_the_service_cbs_and_ibs(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    set_regime(f.firm.id, "lucro_presumido", "competencia").await?;
    issue_invoice(&f, 1_000_000, "2027-06-01").await?;
    query!("UPDATE firms SET iss_fixo = TRUE, iss_rate_bps = NULL WHERE id = {f.firm.id}")
        .update()
        .await?;
    let month = date(2027, 6, 1);
    let unknown = taxes::compute(f.firm.id, month).await?;
    assert_eq!(unknown.not_calculated.as_deref(), Some("iss_fixo_sem_valor"));

    let current = taxes::profile(f.firm.id).await?;
    let mut update = profile_update(&current);
    update.iss_fixed_per_professional_cents = 18_000;
    update.iss_professionals_count = 3;
    taxes::save_profile(f.firm.id, f.admin.id, current.revision, &update).await?;
    let june = taxes::compute(f.firm.id, month).await?;
    let iss = line(&june, "iss");
    assert_eq!((iss.base_cents, iss.rate_ppm, iss.estimated_cents), (0, 0, 54_000));
    let (cbs, ibs) = (line(&june, "cbs"), line(&june, "ibs"));
    assert_eq!(cbs.base_cents + cbs.estimated_cents + ibs.estimated_cents, 1_000_000);

    set_regime(f.firm.id, "lucro_presumido", "caixa").await?;
    let cash = taxes::compute(f.firm.id, month).await?;
    let basis = |tribute| cash.basis_of(line(&cash, tribute));
    assert_eq!(
        [basis("irpj"), basis("cbs"), basis("iss")],
        ["caixa", "competencia", "valor_fixo"]
    );
    Ok(())
}

/// An invoice from before the rules can be paid after they start. Its PIS and COFINS have no tax left to reduce.
#[laravel::test]
async fn an_old_withholding_is_shown_and_never_lost_without_a_word(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    set_regime(f.firm.id, "lucro_presumido", "caixa").await?;
    let (_, title) = issue_old_invoice(&f, 1_000_000, "2026-12-10").await?;
    let bank = account(&f).await?;
    settle(&f, bank, title, 938_500, "2027-06-15").await?;
    let june = taxes::compute(f.firm.id, date(2027, 6, 1)).await?;
    assert_eq!((june.credits.csrf_cents, june.credits.csll_cents), (46_500, 0));
    assert_eq!(amounts(&june, "csll"), (28_800, 10_000, 18_800));
    assert_eq!(
        (line(&june, "csll").excess_credit_cents, june.excess_credit_cents),
        (36_500, 36_500)
    );
    assert_eq!(amounts(&june, "cbs").0, 0, "the service is from December");
    Ok(())
}

#[laravel::test]
async fn an_invoice_without_calculated_contributions_is_mentioned(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    set_regime(f.firm.id, "lucro_presumido", "caixa").await?;
    let (_, title) = issue_invoice(&f, 1_000_000, "2026-12-10").await?;
    let bank = account(&f).await?;
    settle(&f, bank, title, 985_000, "2027-06-15").await?;
    assert!(has(
        &taxes::compute(f.firm.id, date(2027, 6, 1)).await?,
        "retencao_nao_calculada"
    ));
    assert!(!has(
        &taxes::compute(f.firm.id, date(2027, 7, 1)).await?,
        "retencao_nao_calculada"
    ));
    set_regime(f.firm.id, "lucro_presumido", "competencia").await?;
    assert!(!has(
        &taxes::compute(f.firm.id, date(2027, 6, 1)).await?,
        "retencao_nao_calculada"
    ));
    Ok(())
}

/// LC 224/2025: R$ 5.000.000,00 a year, which is R$ 1.250.000,00 in each quarter.
#[laravel::test]
async fn a_quarter_above_the_limit_says_that_the_presumption_rises(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    set_regime(f.firm.id, "lucro_presumido", "competencia").await?;
    issue_invoice(&f, 125_000_000, "2027-04-01").await?;
    issue_invoice(&f, 100, "2027-06-01").await?;
    for (month, warned) in [(5, false), (6, true), (7, false)] {
        let computed = taxes::compute(f.firm.id, date(2027, month, 1)).await?;
        assert_eq!(has(&computed, "presuncao_majorada"), warned, "{month}");
        assert_eq!(computed.presumption_increase.is_some(), warned, "{month}");
    }
    Ok(())
}

/// R$ 1.000.000,00 in each of January, February and March. LC 239/2026, art. 15: IRPJ has 20% from January and CSLL
/// only from March. January and February count against the limit even when ActaZ does not calculate them.
#[laravel::test]
async fn the_first_quarter_of_2027_has_both_increases_of_the_csll(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    set_regime(f.firm.id, "lucro_presumido", "competencia").await?;
    for issued_on in ["2027-01-10", "2027-02-10", "2027-03-10"] {
        issue_invoice(&f, 100_000_000, issued_on).await?;
    }
    assert_quarter_month(f.firm.id, 3, Some(100_000_000), (5_760_000, 3_456_000)).await?;
    app.resolve::<TaxStartOverride>().await.set("2027-01-01");
    assert_quarter_month(f.firm.id, 1, None, (4_800_000, 2_880_000)).await?;
    assert_quarter_month(f.firm.id, 2, Some(75_000_000), (5_520_000, 3_096_000)).await?;
    Ok(())
}

async fn assert_quarter_month(
    firm_id: i64,
    month: i8,
    excess_cents: Option<i64>,
    (irpj, csll): (i64, i64),
) -> laravel::Result<()> {
    let computed = taxes::compute(firm_id, date(2027, month, 1)).await?;
    let increase = computed.presumption_increase;
    assert_eq!(increase.map(|i| i.excess_cents), excess_cents, "{month}");
    assert_eq!(
        (amounts(&computed, "irpj").0, amounts(&computed, "csll").0),
        (irpj, csll),
        "{month}"
    );
    Ok(())
}

async fn april_excess(firm_id: i64) -> laravel::Result<Option<i64>> {
    let april = taxes::compute(firm_id, date(2027, 4, 1)).await?;
    Ok(april.presumption_increase.map(|i| i.excess_cents))
}

/// R$ 500.000,00 in the first quarter and R$ 2.500.000,00 in April. The unused R$ 750.000,00 counts only when ActaZ has
/// revenue from before the first quarter started.
#[laravel::test]
async fn an_unused_limit_counts_only_with_the_history_to_prove_it(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    set_regime(f.firm.id, "lucro_presumido", "competencia").await?;
    issue_invoice(&f, 50_000_000, "2027-02-10").await?;
    issue_invoice(&f, 250_000_000, "2027-04-10").await?;
    assert_eq!(april_excess(f.firm.id).await?, Some(125_000_000));
    issue_invoice(&f, 100, "2026-12-10").await?;
    assert_eq!(april_excess(f.firm.id).await?, Some(50_000_000));
    Ok(())
}

/// IN RFB 2.305/2025, art. 15 §5º: the last quarter checks the year. The estimate only says that increase can come back.
#[laravel::test]
async fn the_last_quarter_mentions_the_check_of_the_year(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    set_regime(f.firm.id, "lucro_presumido", "competencia").await?;
    issue_invoice(&f, 200_000_000, "2027-02-10").await?;
    issue_invoice(&f, 10_000_000, "2027-10-05").await?;
    let march = taxes::compute(f.firm.id, date(2027, 3, 1)).await?;
    let october = taxes::compute(f.firm.id, date(2027, 10, 1)).await?;
    assert!(!has(&march, "presuncao_ajuste_anual"));
    assert!(has(&october, "presuncao_ajuste_anual") && !has(&october, "presuncao_majorada"));
    Ok(())
}
