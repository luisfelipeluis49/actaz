use app::services::crm_proposals::valid_until;
use app::support::fees::{FeeInput, FeeMode, Severity, assess};
use laravel::time::civil::Date;

fn success(bps: u16, sucumbencia: i64) -> FeeInput {
    FeeInput {
        mode: Some(FeeMode::Exito),
        percentage_bps: Some(bps),
        benefit_cents: Some(10_000_000),
        sucumbencia_cents: Some(sucumbencia),
        success_in_money: Some(true),
        ..FeeInput::default()
    }
}

#[test]
fn ced_arts_49_50_gemini_examples_and_inclusive_boundaries() {
    for (bps, sucumbencia, total, warn, block) in [
        (3000, 1_000_000, 3_000_000, false, false),
        (4500, 2_000_000, 4_500_000, true, true),
        (3000, 2_000_000, 3_000_000, false, false),
        (3001, 1_999_000, 3_001_000, true, false),
        (3000, 2_000_001, 3_000_000, false, true),
    ] {
        let result = assess(&success(bps, sucumbencia), "civel", None);
        assert_eq!(result.contractual_cents, Some(total));
        assert_eq!(result.findings.iter().any(|f| f.code == "success_moderation"), warn);
        assert_eq!(result.findings.iter().any(|f| f.severity == Severity::Block), block);
    }
}

#[test]
fn eoab_art_22_calculates_all_six_modes_and_rounds_half_a_cent_up() {
    for (mode, expected) in [
        (FeeMode::Fixo, 123),
        (FeeMode::PercentualSobreValorCausa, 51),
        (FeeMode::Exito, 100),
        (FeeMode::PorHora, 369),
        (FeeMode::MensalPartido, 369),
        (FeeMode::Hibrido, 223),
    ] {
        let input = FeeInput {
            mode: Some(mode),
            fixed_cents: Some(123),
            claim_cents: Some(101),
            units: Some(3),
            ..success(5000, 0)
        };
        let input = FeeInput {
            benefit_cents: Some(200),
            ..input
        };
        assert_eq!(assess(&input, "civel", None).contractual_cents, Some(expected));
    }
}

#[test]
fn ced_arts_30_48_49_50_money_minimum_and_practice_findings() {
    let mut input = success(3000, 0);
    assert_practice_and_minimum_findings(&mut input);
    assert_practice_moderation_thresholds();
    assert!(assess(&input, "civel", Some(3_000_000)).findings.is_empty());
    input.success_in_money = Some(false);
    assert!(
        assess(&input, "civel", None)
            .findings
            .iter()
            .any(|f| f.code == "success_in_money")
    );
    assert_pro_bono_findings();
}

fn assert_practice_and_minimum_findings(input: &mut FeeInput) {
    for (area, code) in [
        ("trabalhista", "practice_moderation"),
        ("previdenciario", "practice_moderation"),
        ("criminal", "pure_success_ethics"),
        ("familia", "pure_success_ethics"),
    ] {
        input.family_without_economic_content = area == "familia";
        let result = assess(input, area, Some(3_000_001));
        assert!(
            result
                .findings
                .iter()
                .any(|f| f.code == code && f.severity == Severity::Warn)
        );
        assert!(result.findings.iter().any(|f| f.code == "below_minimum"));
    }
}

fn assert_practice_moderation_thresholds() {
    for area in ["trabalhista", "previdenciario"] {
        for mode in [FeeMode::Exito, FeeMode::Hibrido] {
            for (bps, warns) in [(1000, false), (2000, false), (2001, true)] {
                assert_eq!(warns_practice_moderation(area, mode, bps), warns, "{area} at {bps} bp");
            }
        }
    }
}

fn warns_practice_moderation(area: &str, mode: FeeMode, bps: u16) -> bool {
    let fee = FeeInput {
        mode: Some(mode),
        fixed_cents: Some(100_000),
        ..success(bps, 0)
    };
    assess(&fee, area, None)
        .findings
        .iter()
        .any(|f| f.code == "practice_moderation")
}

fn assert_pro_bono_findings() {
    let free = FeeInput {
        mode: Some(FeeMode::Fixo),
        fixed_cents: Some(0),
        pro_bono: true,
        ..Default::default()
    };
    assert!(
        assess(&free, "civel", Some(100))
            .findings
            .iter()
            .any(|f| f.code == "pro_bono")
    );
    assert!(
        assess(
            &FeeInput {
                fixed_cents: Some(1),
                ..free
            },
            "civel",
            None
        )
        .findings
        .iter()
        .any(|f| f.severity == Severity::Block)
    );
}

#[test]
fn ced_art_50_uses_the_rounded_fee_and_exact_half_of_an_odd_benefit() {
    let result = assess(
        &FeeInput {
            benefit_cents: Some(101),
            ..success(5000, 0)
        },
        "civel",
        None,
    );
    assert_eq!(result.contractual_cents, Some(51));
    assert!(result.findings.iter().any(|f| f.code == "quota_litis_limit"));
}

#[test]
fn cc_art_132_gemini_validity_examples_and_weekday_holiday() {
    for (sent, days, expected) in [
        ("2027-03-08", 15, "2027-03-23"),
        ("2027-04-01", 30, "2027-05-03"),
        ("2027-04-20", 1, "2027-04-22"),
    ] {
        let sent = sent.parse::<Date>().unwrap();
        assert_eq!(valid_until(sent, days).unwrap().to_string(), expected);
        assert!(valid_until(sent, 0).is_err());
    }
}
