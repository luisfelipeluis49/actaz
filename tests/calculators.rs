//! Legal calculators (#69, ADR 0070): worked examples checked by hand, invariants, rejections, the permission gate and
//! the firm scoping of `calculadoras.usar`. Pure tests need no database; the HTTP and tenant tests seed one.

use app::models::{Firm, FirmUser, Profile, User};
use app::seeders;
use app::services::calculators::fixed::{Ratio, div_round, growth_factor};
use app::services::calculators::severance::{self, SeveranceInput, months_counted, notice_days};
use app::services::calculators::{
    AmortizationSystem, InterestMode, MonthlyIndex, USE_PERMISSION, correct_debt, installment_plan, interest,
    percentage_fee,
};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::civil::Date;

const PAGE: &str = "/erp/juridico/calculadoras";

fn date(text: &str) -> Date {
    text.parse().expect("valid test date")
}

fn one_percent() -> Ratio {
    Ratio::from_ppm(10_000)
}

// ---------------------------------------------------------------------------------------------------------------------
// Interest: simple, compound and pro-rata
// ---------------------------------------------------------------------------------------------------------------------

#[test]
fn simple_interest_is_pro_rata_on_a_thirty_day_month() {
    // R$ 10.000,00 at 1% a month for 30 days is R$ 100,00.
    assert_eq!(
        interest(1_000_000, 30, one_percent(), InterestMode::Simple),
        Some(10_000)
    );
    // The same principal for 15 days is half of that.
    assert_eq!(
        interest(1_000_000, 15, one_percent(), InterestMode::Simple),
        Some(5_000)
    );
}

#[test]
fn compound_interest_compounds_whole_months_and_pro_rates_the_rest() {
    // Sixty days is two commercial months: 1,01 × 1,01 = 1,0201, so R$ 201,00 on R$ 10.000,00.
    assert_eq!(
        interest(1_000_000, 60, one_percent(), InterestMode::Compound),
        Some(20_100)
    );
    // Thirty days equals simple interest for one month.
    assert_eq!(
        interest(1_000_000, 30, one_percent(), InterestMode::Compound),
        Some(10_000)
    );
}

#[test]
fn interest_rounds_an_exact_half_cent_up() {
    // 50 centavos at 1% for 30 days is exactly 0,5 centavo, which rounds up to 1.
    assert_eq!(interest(50, 30, one_percent(), InterestMode::Simple), Some(1));
    // 49 centavos is 0,49 centavo, which rounds down to 0.
    assert_eq!(interest(49, 30, one_percent(), InterestMode::Simple), Some(0));
    assert_eq!(div_round(1, 2), Some(1));
}

#[test]
fn zero_rate_and_zero_days_produce_no_interest() {
    assert_eq!(interest(1_000_000, 90, Ratio::ZERO, InterestMode::Compound), Some(0));
    assert_eq!(interest(1_000_000, 0, one_percent(), InterestMode::Simple), Some(0));
    assert_eq!(interest(1_000_000, -1, one_percent(), InterestMode::Simple), None);
}

#[test]
fn compound_power_overflow_is_reported_not_wrapped() {
    assert_eq!(growth_factor(Ratio::from_ppm(1_000_000), 360), None);
    assert_eq!(
        interest(1_000_000, 360 * 30, Ratio::from_ppm(1_000_000), InterestMode::Compound),
        None
    );
}

// ---------------------------------------------------------------------------------------------------------------------
// Monetary correction by monthly index
// ---------------------------------------------------------------------------------------------------------------------

fn index_pair(year: i32, month: u32, ppm: i64) -> MonthlyIndex {
    MonthlyIndex {
        year,
        month,
        rate: Ratio::from_ppm(ppm),
    }
}

#[test]
fn correction_worked_example_matches_the_hand_computation() {
    // R$ 10.000,00 from 15/01/2026 to 15/03/2026. Indices apply to Feb and Mar (the start month is excluded).
    // 1.000.000 × 1,01 = 1.010.000; × 1,01 = 1.020.100. Interest at 1% simple over 59 days on 1.020.100:
    // 10.201 × 59 / 30 = 20.061,97, which rounds to 20.062.
    let indices = [index_pair(2026, 2, 10_000), index_pair(2026, 3, 10_000)];
    let result = correct_debt(
        1_000_000,
        date("2026-01-15"),
        date("2026-03-15"),
        &indices,
        one_percent(),
        InterestMode::Simple,
    )
    .expect("valid correction");

    assert_eq!(result.days, 59);
    assert_eq!(result.steps.len(), 2);
    assert_eq!(result.steps[0].after, 1_010_000);
    assert_eq!(result.corrected, 1_020_100);
    assert_eq!(result.correction, 20_100);
    assert_eq!(result.interest, 20_062);
    assert_eq!(result.total, 1_040_162);
}

#[test]
fn a_start_and_end_in_the_same_month_need_no_index() {
    let result = correct_debt(
        250_000,
        date("2026-05-01"),
        date("2026-05-31"),
        &[],
        Ratio::ZERO,
        InterestMode::Simple,
    )
    .expect("valid correction");
    assert_eq!(result.corrected, 250_000);
    assert_eq!(result.total, 250_000);
}

#[test]
fn correction_rejects_missing_duplicate_and_extra_index_months() {
    let (start, end) = (date("2026-01-15"), date("2026-03-15"));
    let missing = [index_pair(2026, 2, 10_000)];
    let duplicate = [
        index_pair(2026, 2, 10_000),
        index_pair(2026, 2, 10_000),
        index_pair(2026, 3, 10_000),
    ];
    let extra = [
        index_pair(2026, 1, 10_000),
        index_pair(2026, 2, 10_000),
        index_pair(2026, 3, 10_000),
    ];
    for indices in [&missing[..], &duplicate[..], &extra[..]] {
        let error = correct_debt(1_000_000, start, end, indices, one_percent(), InterestMode::Simple)
            .expect_err("index months must match the period exactly");
        assert_eq!((error.field, error.reason), ("indices", "index_months"));
    }
}

#[test]
fn correction_rejects_negative_absurd_and_backwards_inputs() {
    let indices = [index_pair(2026, 2, 10_000)];
    let (start, end) = (date("2026-01-15"), date("2026-02-15"));

    let zero = correct_debt(0, start, end, &indices, one_percent(), InterestMode::Simple).unwrap_err();
    assert_eq!((zero.field, zero.reason), ("principal", "amount"));

    let too_big = correct_debt(
        10_000_000_001,
        start,
        end,
        &indices,
        one_percent(),
        InterestMode::Simple,
    )
    .unwrap_err();
    assert_eq!((too_big.field, too_big.reason), ("principal", "amount"));

    let negative_index = [index_pair(2026, 2, -1)];
    let bad_rate = correct_debt(1_000, start, end, &negative_index, one_percent(), InterestMode::Simple).unwrap_err();
    assert_eq!((bad_rate.field, bad_rate.reason), ("indices", "rate"));

    let backwards = correct_debt(1_000, end, start, &[], one_percent(), InterestMode::Simple).unwrap_err();
    assert_eq!((backwards.field, backwards.reason), ("end", "order"));

    let absurd_rate = correct_debt(
        1_000,
        start,
        end,
        &indices,
        Ratio::from_ppm(1_000_000),
        InterestMode::Simple,
    )
    .unwrap_err();
    assert_eq!((absurd_rate.field, absurd_rate.reason), ("interest_rate", "rate"));
}

// ---------------------------------------------------------------------------------------------------------------------
// Percentage fee and instalments
// ---------------------------------------------------------------------------------------------------------------------

#[test]
fn percentage_fee_is_base_times_percent_rounded_to_cents() {
    assert_eq!(percentage_fee(1_000_000, Ratio::from_ppm(200_000)), Ok(200_000));
    // 0,5 centavo rounds up: 50 centavos at 1% is 0,5 centavo.
    assert_eq!(percentage_fee(50, one_percent()), Ok(1));
}

#[test]
fn percentage_fee_rejects_zero_and_above_one_hundred_percent() {
    assert_eq!(percentage_fee(1_000, Ratio::ZERO).unwrap_err().field, "percent");
    assert_eq!(
        percentage_fee(1_000, Ratio::from_ppm(1_000_001)).unwrap_err().reason,
        "rate"
    );
}

#[test]
fn price_matches_the_textbook_instalment() {
    // R$ 10.000,00 at 1% a month over 12 months: PMT = 100 × 1,01^12 / (1,01^12 − 1) = 888,4879 → R$ 888,49.
    let plan = installment_plan(1_000_000, 12, one_percent(), AmortizationSystem::Price).expect("valid plan");
    assert_eq!(plan.rows[0].instalment, 88_849);
    assert_eq!(plan.rows[0].interest, 10_000);
    assert_eq!(plan.rows[0].amortization, 78_849);
    assert_eq!(plan.rows[0].balance, 921_151);
}

#[test]
fn sac_matches_the_hand_schedule() {
    // R$ 12.000,00 at 1% over 12 months: amortization R$ 1.000,00 a month, interest on the balance.
    let plan = installment_plan(1_200_000, 12, one_percent(), AmortizationSystem::Sac).expect("valid plan");
    assert_eq!(plan.rows[0].amortization, 100_000);
    assert_eq!(plan.rows[0].interest, 12_000);
    assert_eq!(plan.rows[0].instalment, 112_000);
    assert_eq!(plan.rows[11].interest, 1_000);
    assert_eq!(plan.rows[11].instalment, 101_000);
    // 1% of the balances 12.000 + 11.000 + … + 1.000 is R$ 780,00.
    assert_eq!(plan.total_interest, 78_000);
}

#[test]
fn price_rounds_a_half_cent_instalment_up() {
    // R$ 0,50 for one month at 1%: PMT = 0,50 × 1,01 = 0,505, which rounds up to R$ 0,51.
    let plan = installment_plan(50, 1, one_percent(), AmortizationSystem::Price).expect("valid plan");
    assert_eq!(plan.rows[0].instalment, 51);
    assert_eq!(plan.rows[0].interest, 1);
    assert_eq!(plan.rows[0].balance, 0);
}

#[test]
fn instalment_plans_keep_the_invariants_for_both_systems() {
    let cases = [
        (1_000_000_i64, 12_u32, 10_000_i64),
        (123_457, 7, 2_345),
        (99_999_999, 360, 500),
        (1, 1, 100_000),
        (2_500_075, 36, 0),
    ];
    for (principal, months, ppm) in cases {
        for system in [AmortizationSystem::Price, AmortizationSystem::Sac] {
            let plan = installment_plan(principal, months, Ratio::from_ppm(ppm), system).expect("valid plan");
            let amortized: i64 = plan.rows.iter().map(|row| row.amortization).sum();
            assert_eq!(amortized, principal, "amortizations add up to the principal");
            assert_eq!(
                plan.rows.last().map(|row| row.balance),
                Some(0),
                "final balance is zero"
            );
            assert_eq!(plan.rows.len(), months as usize);
            let paid: i64 = plan.rows.iter().map(|row| row.instalment).sum();
            assert_eq!(paid, plan.total_paid);
            let interest_sum: i64 = plan.rows.iter().map(|row| row.interest).sum();
            assert_eq!(interest_sum, plan.total_interest);
            assert!(plan.rows.iter().all(|row| row.instalment >= 0 && row.amortization >= 0));
            assert_eq!(
                paid - principal,
                interest_sum,
                "instalments equal principal plus interest"
            );
        }
    }
}

#[test]
fn price_instalments_are_constant_except_the_last_residual() {
    let plan = installment_plan(1_000_000, 12, one_percent(), AmortizationSystem::Price).expect("valid plan");
    let first = plan.rows[0].instalment;
    for row in &plan.rows[..11] {
        assert_eq!(row.instalment, first);
    }
    assert!(
        (plan.rows[11].instalment - first).abs() <= 12,
        "the residual is a few cents at most"
    );
}

#[test]
fn installment_rejections_cover_months_rates_and_overflow() {
    assert_eq!(
        installment_plan(1_000, 0, one_percent(), AmortizationSystem::Price)
            .unwrap_err()
            .reason,
        "months"
    );
    assert_eq!(
        installment_plan(1_000, 361, one_percent(), AmortizationSystem::Sac)
            .unwrap_err()
            .reason,
        "months"
    );
    assert_eq!(
        installment_plan(1_000, 12, Ratio::from_ppm(100_001), AmortizationSystem::Price)
            .unwrap_err()
            .reason,
        "rate"
    );
    let overflow = installment_plan(1_000_000, 360, Ratio::from_ppm(100_000), AmortizationSystem::Price).unwrap_err();
    assert_eq!(overflow.reason, "overflow");
}

// ---------------------------------------------------------------------------------------------------------------------
// Labour severance (verbas rescisórias)
// ---------------------------------------------------------------------------------------------------------------------

#[test]
fn notice_grows_three_days_per_full_year_after_the_first_up_to_ninety() {
    assert_eq!(notice_days(0), 30);
    assert_eq!(notice_days(1), 30);
    assert_eq!(notice_days(2), 33);
    assert_eq!(notice_days(6), 45);
    assert_eq!(notice_days(21), 90);
    assert_eq!(notice_days(40), 90);
}

#[test]
fn the_fifteen_day_fraction_rule_decides_whether_a_month_counts() {
    // 15 days inside January counts; 14 days do not.
    assert_eq!(months_counted(date("2026-01-16"), date("2026-01-30")), 1);
    assert_eq!(months_counted(date("2026-01-17"), date("2026-01-30")), 0);
    // A full year is twelve months.
    assert_eq!(months_counted(date("2026-01-01"), date("2026-12-31")), 12);
    assert_eq!(months_counted(date("2026-03-01"), date("2026-02-01")), 0);
}

#[test]
fn severance_worked_example_matches_the_hand_computation() {
    // Salary R$ 3.000,00. Admitted 10/03/2020, dismissed 20/12/2026, FGTS balance R$ 20.000,00.
    // Six full years, so notice = 30 + 3 × 5 = 45 days, projected end 03/02/2027.
    // Balance of salary: 20/30 × 3.000 = 2.000,00. Notice: 45/30 × 3.000 = 4.500,00.
    // 13º: 12 avos of 2026 (dismissal year, notice projected to 31/12) plus January 2027 (February 1 to 3 does not
    // count): 13 avos = 3.250,00.
    // Vacation: period from 10/03/2026 to 03/02/2027 has 11 months: 2.750,00, plus 1/3 = 916,67 (rounded).
    // FGTS fine: 40% of 20.000,00 = 8.000,00.
    let result = severance::severance(&SeveranceInput {
        salary: 300_000,
        admission: date("2020-03-10"),
        dismissal: date("2026-12-20"),
        fgts_balance: 2_000_000,
    })
    .expect("valid severance");

    assert_eq!(result.full_years, 6);
    assert_eq!(result.notice_days, 45);
    assert_eq!(result.projected_end, "2027-02-03");
    assert_eq!(result.thirteenth_months, 13);
    assert_eq!(result.vacation_months, 11);
    assert_eq!(result.vacation_period_start, "2026-03-10");

    let amounts: Vec<(&str, i64)> = result.items.iter().map(|item| (item.key, item.amount)).collect();
    assert_eq!(
        amounts,
        vec![
            ("saldo_salario", 200_000),
            ("aviso_previo", 450_000),
            ("decimo_terceiro", 325_000),
            ("ferias_proporcionais", 275_000),
            ("terco_ferias", 91_667),
            ("multa_fgts", 800_000),
        ]
    );
    assert_eq!(result.total, 2_141_667);
}

#[test]
fn a_dismissal_inside_the_first_year_uses_thirty_days_and_the_fraction_rule() {
    // Salary R$ 3.000,00. Admitted 01/06/2025, dismissed 10/06/2025, no FGTS.
    // Balance of salary: 10/30 × 3.000 = 1.000,00. Notice 30 days: 3.000,00, projected end 10/07/2025.
    // 13º and vacation: June counts, July 1 to 10 does not, so one month each: 250,00 and 250,00 + 83,33.
    let result = severance::severance(&SeveranceInput {
        salary: 300_000,
        admission: date("2025-06-01"),
        dismissal: date("2025-06-10"),
        fgts_balance: 0,
    })
    .expect("valid severance");

    assert_eq!(result.full_years, 0);
    assert_eq!(result.notice_days, 30);
    assert_eq!(result.projected_end, "2025-07-10");
    assert_eq!(result.thirteenth_months, 1);
    assert_eq!(result.vacation_months, 1);
    assert_eq!(result.total, 100_000 + 300_000 + 25_000 + 25_000 + 8_333);
}

#[test]
fn severance_rejects_zero_salary_reversed_dates_and_absurd_service() {
    let base = SeveranceInput {
        salary: 300_000,
        admission: date("2020-01-01"),
        dismissal: date("2020-06-01"),
        fgts_balance: 0,
    };
    assert_eq!(
        severance::severance(&SeveranceInput { salary: 0, ..base })
            .unwrap_err()
            .field,
        "salary"
    );
    let reversed = SeveranceInput {
        admission: date("2021-01-01"),
        ..base
    };
    assert_eq!(severance::severance(&reversed).unwrap_err().reason, "order");
    let century = SeveranceInput {
        admission: date("1900-01-01"),
        dismissal: date("2020-06-01"),
        ..base
    };
    assert_eq!(severance::severance(&century).unwrap_err().reason, "period");
    let negative_fgts = SeveranceInput {
        fgts_balance: -1,
        ..base
    };
    assert_eq!(severance::severance(&negative_fgts).unwrap_err().field, "fgts_balance");
}

// ---------------------------------------------------------------------------------------------------------------------
// Permission and firm scoping (HTTP)
// ---------------------------------------------------------------------------------------------------------------------

async fn user_by_email(email: &str) -> laravel::Result<User> {
    User::query().filter(User::email.eq(email)).first_or_fail().await
}

#[laravel::test]
async fn members_with_the_permission_compute_and_others_are_refused(app: Application) -> laravel::Result<()> {
    app.seed(seeders::database).await;
    let admin = user_by_email("admin@gammarogoncalves.com.br").await?;
    let colaborador = user_by_email("colaborador@gammarogoncalves.com.br").await?;

    app.get(PAGE).acting_as(&admin).await.assert_ok();
    app.get(PAGE).acting_as(&colaborador).await.assert_forbidden();

    app.post(format!("{PAGE}/honorarios"))
        .acting_as(&colaborador)
        .form([("base", "10.000,00".to_string()), ("percent", "20".to_string())])
        .await
        .assert_forbidden();

    app.post(format!("{PAGE}/honorarios"))
        .acting_as(&admin)
        .form([("base", "10.000,00".to_string()), ("percent", "20".to_string())])
        .await
        .assert_ok();

    // Invalid pt-BR input goes back with a validation error, not a 500.
    app.post(format!("{PAGE}/honorarios"))
        .acting_as(&admin)
        .form([("base", "abc".to_string()), ("percent", "20".to_string())])
        .await
        .assert_status(302);
    Ok(())
}

#[laravel::test]
async fn the_permission_is_scoped_to_the_firm_of_the_membership(app: Application) -> laravel::Result<()> {
    app.seed(seeders::database).await;
    let colaborador = user_by_email("colaborador@gammarogoncalves.com.br").await?;
    let home = Firm::query()
        .filter(Firm::slug.eq("gammaro-goncalves"))
        .first_or_fail()
        .await?;
    let foreign = create!(Firm::factory() {
        name: "Outro Escritório Calculadoras",
        slug: "outro-escritorio-calculadoras",
    })
    .await?;
    let autonomous = Profile::query()
        .filter(Profile::name.eq("AutonomousLawyer"))
        .first_or_fail()
        .await?;
    create!(FirmUser {
        firm_id: foreign.id,
        user_id: colaborador.id,
        profile_id: autonomous.id,
        active: true,
        status: "ativo".to_string(),
    })
    .await?;

    // The grant lives in the foreign firm only: the same person has no calculator access at home.
    assert!(FirmUser::user_has_permission(colaborador.id, foreign.id, USE_PERMISSION).await?);
    assert!(!FirmUser::user_has_permission(colaborador.id, home.id, USE_PERMISSION).await?);
    Ok(())
}
