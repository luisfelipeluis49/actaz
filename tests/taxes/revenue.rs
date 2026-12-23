use super::{Fixture, account, category, date, fixture, issue_invoice, line, profile_update, set_regime, settle};
use app::services::finance;
use app::services::taxes::{self};
use laravel::db::query;
use laravel::testing::prelude::*;

#[laravel::test]
async fn partial_settlements_carry_a_proportional_share_that_adds_up(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    set_regime(f.firm.id, "lucro_presumido", "caixa").await?;
    let (_, title) = issue_invoice(&f, 1_000_000, "2027-06-01").await?;
    let bank = account(&f).await?;
    // Half in June, half in July.
    settle(&f, bank, title, 487_500, "2027-06-15").await?;
    settle(&f, bank, title, 487_500, "2027-07-10").await?;

    let june = taxes::compute(f.firm.id, date(2027, 6, 1)).await?;
    let july = taxes::compute(f.firm.id, date(2027, 7, 1)).await?;
    assert_eq!(june.gross_revenue_cents, 500_000);
    assert_eq!(july.gross_revenue_cents, 500_000);
    assert_eq!(june.credits.irrf_cents + july.credits.irrf_cents, 15_000);
    assert_eq!(june.credits.csll_cents + july.credits.csll_cents, 10_000);
    assert_eq!(june.credits.irrf_cents, 7_500);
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
            issued_on: "2027-06-05",
            due_on: "2027-06-30",
            competence_month: "2027-06-01",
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
    app: Application,
) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    set_regime(f.firm.id, "lucro_presumido", "competencia").await?;
    issue_invoice(&f, 1_000_000, "2027-06-01").await?;
    record_reimbursement_title(&f).await?;

    let computation = taxes::compute(f.firm.id, date(2027, 6, 1)).await?;
    assert_eq!(computation.basis, "competencia");
    assert_eq!(
        computation.gross_revenue_cents, 1_000_000,
        "no cash needed; reimbursements excluded"
    );
    assert_eq!(computation.credits.irrf_cents, 15_000);
    assert_eq!(computation.credits.csll_cents, 10_000);
    assert_eq!(computation.net_due_cents, 163_805);
    // The same invoice is not in the neighbouring months.
    assert_eq!(
        taxes::compute(f.firm.id, date(2027, 5, 1)).await?.gross_revenue_cents,
        0
    );
    assert_eq!(
        taxes::compute(f.firm.id, date(2027, 7, 1)).await?.gross_revenue_cents,
        0
    );
    Ok(())
}

#[laravel::test]
async fn excess_credit_is_shown_but_never_makes_a_tribute_negative(app: Application) -> laravel::Result<()> {
    let f = fixture(&app).await?;
    set_regime(f.firm.id, "lucro_presumido", "competencia").await?;
    issue_invoice(&f, 1_000_000, "2027-06-01").await?;
    // Zero out the rates that the credits are applied to: the credit has nothing to absorb.
    let current = taxes::profile(f.firm.id).await?;
    let mut update = profile_update(&current);
    update.irpj_bps = 0;
    update.irpj_additional_bps = 0;
    taxes::save_profile(f.firm.id, f.admin.id, current.revision, &update).await?;

    let computation = taxes::compute(f.firm.id, date(2027, 6, 1)).await?;
    let irpj = line(&computation, "irpj");
    assert_eq!((irpj.estimated_cents, irpj.credit_cents, irpj.net_due_cents), (0, 0, 0));
    assert_eq!(irpj.excess_credit_cents, 15_000);
    assert_eq!(computation.excess_credit_cents, 15_000);
    Ok(())
}
