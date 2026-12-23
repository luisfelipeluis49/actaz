use super::{
    Fixture, account, category, date, fixture, issue_invoice, issue_old_invoice, line, profile_update, set_regime,
    settle,
};
use app::services::finance;
use app::services::taxes::{self};
use laravel::db::query;
use laravel::testing::prelude::*;

#[laravel::test]
async fn presumido_on_cash_basis_adds_back_the_withholding_and_credits_it(_: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    set_regime(f.firm.id, "lucro_presumido", "caixa").await?;
    // R$ 10.000,00 invoice: IRRF 1,5 % = 150,00 and CSRF 4,65 % = 465,00 are withheld, so R$ 9.385,00 is received.
    let (_, title) = issue_old_invoice(&f, 1_000_000, "2026-10-01").await?;
    let bank = account(&f).await?;
    settle(&f, bank, title, 938_500, "2026-10-15").await?;

    let computation = taxes::compute(f.firm.id, date(2026, 10, 1)).await?;
    assert_eq!(computation.regime, "lucro_presumido");
    assert_eq!(computation.basis, "caixa");
    assert_eq!(
        computation.gross_revenue_cents, 1_000_000,
        "cash received plus the withheld amounts"
    );
    assert_eq!(
        (
            computation.credits.irrf_cents,
            computation.credits.csrf_cents,
            computation.credits.iss_cents
        ),
        (15_000, 46_500, 0)
    );

    assert_presumido_breakdown(&computation);
    Ok(())
}

fn assert_presumido_breakdown(computation: &taxes::TaxComputation) {
    // Base 32 % = 3.200,00. IRPJ 480,00 − IRRF 150,00; CSLL 288,00 − 100,00; PIS 65,00 − 65,00; COFINS 300,00 − 300,00;
    // ISS 5 % = 500,00 (nothing withheld).
    let irpj = line(computation, "irpj");
    assert_eq!(
        (irpj.estimated_cents, irpj.credit_cents, irpj.net_due_cents),
        (48_000, 15_000, 33_000)
    );
    assert_eq!(line(computation, "irpj_adicional").estimated_cents, 0);
    let csll = line(computation, "csll");
    assert_eq!(
        (csll.estimated_cents, csll.credit_cents, csll.net_due_cents),
        (28_800, 10_000, 18_800)
    );
    let pis = line(computation, "pis");
    assert_eq!(
        (pis.estimated_cents, pis.credit_cents, pis.net_due_cents),
        (6_500, 6_500, 0)
    );
    let cofins = line(computation, "cofins");
    assert_eq!(
        (cofins.estimated_cents, cofins.credit_cents, cofins.net_due_cents),
        (30_000, 30_000, 0)
    );
    let iss = line(computation, "iss");
    assert_eq!(
        (iss.estimated_cents, iss.credit_cents, iss.net_due_cents),
        (50_000, 0, 50_000)
    );
    assert_eq!(computation.estimated_cents, 163_300);
    assert_eq!(computation.credits_applied_cents, 61_500);
    assert_eq!(computation.net_due_cents, 101_800);
    assert_eq!(computation.excess_credit_cents, 0);

    // DARF lines are due on the 25th of the following month (Friday 25/11/2026); the ISS on the 10th (Tuesday).
    assert_eq!(irpj.due_on.as_deref(), Some("2026-11-25"));
    assert_eq!(iss.due_on.as_deref(), Some("2026-11-10"));
}

#[laravel::test]
async fn partial_settlements_carry_a_proportional_share_that_adds_up(_: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    set_regime(f.firm.id, "lucro_presumido", "caixa").await?;
    let (_, title) = issue_old_invoice(&f, 1_000_000, "2026-10-01").await?;
    let bank = account(&f).await?;
    // Half in October, half in November.
    settle(&f, bank, title, 469_250, "2026-10-15").await?;
    settle(&f, bank, title, 469_250, "2026-11-10").await?;

    let october = taxes::compute(f.firm.id, date(2026, 10, 1)).await?;
    let november = taxes::compute(f.firm.id, date(2026, 11, 1)).await?;
    assert_eq!(october.gross_revenue_cents, 500_000);
    assert_eq!(november.gross_revenue_cents, 500_000);
    assert_eq!(october.credits.irrf_cents + november.credits.irrf_cents, 15_000);
    assert_eq!(october.credits.csrf_cents + november.credits.csrf_cents, 46_500);
    assert_eq!(october.credits.irrf_cents, 7_500);
    Ok(())
}

async fn record_reimbursement_title(f: &Fixture) -> laravel::Result<()> {
    // A reimbursement title is not revenue.
    let reimbursement = category(f.firm.id, "reembolso_despesas").await?;
    finance::create_titles(
        f.firm.id,
        finance::NewTitle {
            kind: "receber",
            category_id: reimbursement,
            default_account_id: None,
            contact_id: Some(f.client.id),
            legal_case_id: None,
            description: "Reembolso de custas",
            document_number: None,
            issued_on: "2026-10-05",
            due_on: "2026-10-30",
            competence_month: "2026-10-01",
            amount_cents: 77_700,
            installments: 1,
            created_by: query!("SELECT id FROM firm_user WHERE firm_id = {f.firm.id} AND user_id = {f.admin.id}")
                .scalar::<i64>()
                .await?
                .expect("membership"),
            audit_user_id: f.admin.id,
        },
    )
    .await?;
    Ok(())
}

#[laravel::test]
async fn accrual_uses_issued_invoices_by_competence_and_their_stored_withholding(
    _: Application,
) -> laravel::Result<()> {
    let f = fixture().await?;
    set_regime(f.firm.id, "lucro_presumido", "competencia").await?;
    issue_old_invoice(&f, 1_000_000, "2026-10-01").await?;
    record_reimbursement_title(&f).await?;

    let computation = taxes::compute(f.firm.id, date(2026, 10, 1)).await?;
    assert_eq!(computation.basis, "competencia");
    assert_eq!(
        computation.gross_revenue_cents, 1_000_000,
        "no cash needed; reimbursements excluded"
    );
    assert_eq!(computation.credits.irrf_cents, 15_000);
    assert_eq!(computation.credits.csrf_cents, 46_500);
    assert_eq!(computation.net_due_cents, 101_800);
    // The same invoice is not in the neighbouring months.
    assert_eq!(
        taxes::compute(f.firm.id, date(2026, 9, 1)).await?.gross_revenue_cents,
        0
    );
    assert_eq!(
        taxes::compute(f.firm.id, date(2026, 11, 1)).await?.gross_revenue_cents,
        0
    );
    Ok(())
}

#[laravel::test]
async fn excess_credit_is_shown_but_never_makes_a_tribute_negative(_: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    set_regime(f.firm.id, "lucro_presumido", "competencia").await?;
    issue_old_invoice(&f, 1_000_000, "2026-10-01").await?;
    // Zero out the rates that the credits are applied to: the credit has nothing to absorb.
    let current = taxes::profile(f.firm.id).await?;
    let mut update = profile_update(&current);
    update.irpj_bps = 0;
    update.irpj_additional_bps = 0;
    taxes::save_profile(f.firm.id, f.admin.id, current.revision, &update).await?;

    let computation = taxes::compute(f.firm.id, date(2026, 10, 1)).await?;
    let irpj = line(&computation, "irpj");
    assert_eq!((irpj.estimated_cents, irpj.credit_cents, irpj.net_due_cents), (0, 0, 0));
    assert_eq!(irpj.excess_credit_cents, 15_000);
    assert_eq!(computation.excess_credit_cents, 15_000);
    Ok(())
}

/// Under the new rules only CSLL is withheld, and it is taken off the CSLL of the firm.
#[laravel::test]
async fn csll_withheld_alone_is_a_credit_against_csll(_: Application) -> laravel::Result<()> {
    let f = fixture().await?;
    set_regime(f.firm.id, "lucro_presumido", "caixa").await?;
    let (_, title) = issue_invoice(&f, 1_000_000, "2027-06-01").await?;
    let bank = account(&f).await?;
    settle(&f, bank, title, 975_000, "2027-06-15").await?;
    let computation = taxes::compute(f.firm.id, date(2027, 6, 1)).await?;
    assert_eq!(computation.gross_revenue_cents, 1_000_000);
    let credits = &computation.credits;
    assert_eq!(
        (credits.irrf_cents, credits.csll_cents, credits.csrf_cents),
        (15_000, 10_000, 0)
    );
    assert_eq!(line(&computation, "csll").credit_cents, 10_000);

    set_regime(f.firm.id, "lucro_presumido", "competencia").await?;
    let accrual = taxes::compute(f.firm.id, date(2027, 6, 1)).await?;
    assert_eq!(accrual.credits.csll_cents, 10_000);
    Ok(())
}
