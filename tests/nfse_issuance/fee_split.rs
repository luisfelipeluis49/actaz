//! The agreed fee as service value, CBS and IBS (#459, ADR 0086).

use app::services::nfse::tax_rates::{YearRates, rates_on};
use app::services::nfse::{self, FeeSplit, FeeTaxNotice, SplitRules, UpdateNfseSettingsInput, split_fee};
use laravel::db;
use laravel::testing::prelude::*;

use super::fixtures::{TODAY, national_settings, set_iss, simples_settings, travel};
use super::lifecycle_and_http::seeded_firm_and_admin;

fn rates() -> &'static YearRates {
    rates_on("2027-01-01").expect("rates of 2027")
}

fn rules(iss_rate_bps: Option<i32>, reduction_bps: i64) -> SplitRules<'static> {
    SplitRules {
        rates: rates(),
        iss_rate_bps,
        reduction_bps,
        public_level: None,
    }
}

/// ISS, CBS, and the state and city parts of IBS.
fn taxes(split: &FeeSplit) -> [i64; 4] {
    [
        split.iss_cents,
        split.cbs_cents,
        split.ibs_state_cents,
        split.ibs_city_cents,
    ]
}

#[test]
fn a_thousand_reais_at_five_percent_with_the_reduction() {
    let split = split_fee(100_000, &rules(Some(500), 3_000));
    assert_eq!(split.service_cents, 93_473);
    // Base 887,99: CBS 7,28% and twice 0,035%.
    assert_eq!(taxes(&split), [4_674, 6_465, 31, 31]);
    assert_eq!((split.total_cents(), split.shortfall_cents()), (100_000, 0));
}

/// CBS and IBS of a service value, as the official calculator does it, without the code under test.
fn total_of(service: i64, iss_bps: i64, effective: [i64; 3]) -> i64 {
    let half_even = |product: i64, whole: i64| {
        let (floor, rest) = (product.div_euclid(whole), product.rem_euclid(whole) * 2);
        match rest.cmp(&whole) {
            std::cmp::Ordering::Less => floor,
            std::cmp::Ordering::Greater => floor + 1,
            std::cmp::Ordering::Equal => floor + floor % 2,
        }
    };
    let base = service - half_even(service * iss_bps, 10_000);
    service
        + effective
            .map(|rate| half_even(base * rate, 1_000_000))
            .iter()
            .sum::<i64>()
}

/// Every amount up to R$ 200,00, and larger ones at uneven steps, for many ISS rates and both CBS/IBS rates.
#[test]
fn the_total_never_passes_the_fee_and_no_larger_service_value_fits() {
    let (mut with_gap, mut amounts, mut largest_gap) = (0, 0, 0);
    let fees: Vec<i64> = (0..20_000).chain((20_000..90_000_000).step_by(29_989)).collect();
    for iss_bps in [1_i32, 200, 201, 250, 333, 400, 500] {
        for (reduction, effective) in [(0, [104_000, 500, 500]), (3_000, [72_800, 350, 350])] {
            let rules = rules(Some(iss_bps), reduction);
            for &fee in &fees {
                let split = split_fee(fee, &rules);
                let total = total_of(split.service_cents, iss_bps.into(), effective);
                assert_eq!(split.total_cents(), total, "{fee} at {iss_bps}");
                assert!(total <= fee, "{fee} at {iss_bps}: {total}");
                let next = total_of(split.service_cents + 1, iss_bps.into(), effective);
                assert!(next > fee, "{fee} at {iss_bps}: {next} also fits");
                assert_eq!(split.shortfall_cents(), fee - total);
                amounts += 1;
                with_gap += i64::from(total < fee);
                largest_gap = largest_gap.max(fee - total);
            }
        }
    }
    // Between 1 in 20 and 1 in 8 amounts have no service value that reaches the fee.
    assert!(
        (amounts / 20..amounts / 8).contains(&with_gap),
        "{with_gap} of {amounts}"
    );
    assert_eq!(largest_gap, 2);
}

/// The buyer's government keeps the whole IBS, and only the Union keeps CBS (LC 214/2025, art. 372).
#[test]
fn a_public_buyer_moves_the_ibs_and_lowers_the_rates() {
    let of = |level| {
        let mut rules = rules(Some(500), 0);
        rules.public_level = Some(level);
        split_fee(100_000, &rules)
    };
    // 10,4% and 0,1% less 39,7%: 6,2712% and 0,0603% (0,0302% twice before they are added).
    let (union, state, district, city) = (of("1"), of("2"), of("3"), of("4"));
    assert_eq!(&taxes(&union)[2..], [0, 0]);
    assert_eq!(state, district);
    assert!(state.ibs_state_cents > 0 && state.ibs_city_cents == 0);
    assert!(city.ibs_state_cents == 0 && city.ibs_city_cents == state.ibs_state_cents);
    let private = split_fee(100_000, &rules(Some(500), 0));
    for split in [union, state, city] {
        assert!(split.service_cents > private.service_cents);
        assert_eq!(split.total_cents() + split.shortfall_cents(), 100_000);
    }
}

#[test]
fn only_years_with_a_law_have_rates() {
    assert!(rates_on("2027-12-31").is_some());
    for date in ["2026-12-31", "2028-01-01", "", "20"] {
        assert_eq!(rates_on(date), None, "{date}");
    }
}

type Change = fn(&mut UpdateNfseSettingsInput);

/// A change of the settings, and the CBS and IBS that the warning then shows for R$ 1,000.00.
fn notice_cases() -> [(Change, Option<&'static str>); 4] {
    [
        (|_| {}, Some("9070")),
        (
            |s| {
                s.ibscbs_cst = Some("200".to_owned());
                s.ibscbs_c_class_trib = Some("200052".to_owned());
                s.tax_rules.confirm_ibscbs_reduction = true;
            },
            Some("6527"),
        ),
        (|s| *s = simples_settings(), None),
        (|s| s.op_simp_nac = None, None),
    ]
}

/// The warning beside a fee has a number only when the firm answered everything that decides it.
#[laravel::test]
async fn the_warning_has_a_number_only_for_a_firm_that_is_set_up(app: Application) -> laravel::Result<()> {
    travel(&app, TODAY)?;
    let (firm, admin) = seeded_firm_and_admin().await?;
    db::query!("UPDATE firms SET tax_regime = 'lucro_presumido' WHERE id = {firm.id}")
        .update()
        .await?;
    assert_eq!(nfse::fee_tax_notice(firm.id).await?, None);
    set_iss(firm.id, Some(500), false).await?;
    for (change, expected) in notice_cases() {
        let mut settings = national_settings();
        change(&mut settings);
        nfse::save_settings(&firm, &admin, settings).await?;
        let notice = nfse::fee_tax_notice(firm.id).await?;
        let expected = expected.map(|tax| FeeTaxNotice {
            fee_cents: "100000".to_owned(),
            tax_cents: tax.to_owned(),
        });
        assert_eq!(notice, expected);
    }
    nfse::save_settings(&firm, &admin, national_settings()).await?;
    set_iss(firm.id, None, false).await?;
    assert_eq!(nfse::fee_tax_notice(firm.id).await?, None);
    set_iss(firm.id, Some(500), false).await?;
    assert!(nfse::fee_tax_notice(firm.id).await?.is_some());
    db::query!("UPDATE firms SET tax_regime = 'simples_nacional' WHERE id = {firm.id}")
        .update()
        .await?;
    assert_eq!(nfse::fee_tax_notice(firm.id).await?, None);
    Ok(())
}

/// Before 2027 the warning already speaks of the rules a fee agreed today will meet.
#[laravel::test]
async fn the_warning_looks_ahead_to_2027_and_never_guesses_2028(app: Application) -> laravel::Result<()> {
    let (firm, admin) = seeded_firm_and_admin().await?;
    db::query!("UPDATE firms SET tax_regime = 'lucro_presumido' WHERE id = {firm.id}")
        .update()
        .await?;
    set_iss(firm.id, Some(500), false).await?;
    travel(&app, "2026-12-23T15:00:00Z")?;
    nfse::save_settings(&firm, &admin, national_settings()).await?;
    assert!(nfse::fee_tax_notice(firm.id).await?.is_some());
    travel(&app, "2028-01-05T15:00:00Z")?;
    assert_eq!(nfse::fee_tax_notice(firm.id).await?, None);
    Ok(())
}
