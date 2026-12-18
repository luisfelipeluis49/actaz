use super::date;
use app::services::taxes::calc::{self, PresumidoRates};
use app::services::taxes::{self};

#[test]
fn simples_without_history_uses_the_first_bracket_nominal_rate() {
    // Anexo IV, 1ª faixa: 4,5 %. R$ 10.000,00 of revenue → R$ 450,00.
    let result = calc::simples_das("IV", 0, 1_000_000).expect("annex");
    assert_eq!(
        (result.bracket, result.nominal_ppm, result.das_cents),
        (1, 45_000, 45_000)
    );
    // Anexo III, 1ª faixa: 6 %.
    assert_eq!(calc::simples_das("III", 0, 1_000_000).expect("annex").das_cents, 60_000);
    // Anexo V, 1ª faixa: 15,5 %.
    assert_eq!(calc::simples_das("V", 0, 1_000_000).expect("annex").das_cents, 155_000);
}

#[test]
fn simples_effective_rate_applies_the_deduction_in_one_expression() {
    // Anexo IV, RBT12 R$ 300.000,00 → 2ª faixa: (300.000 × 9 % − 8.100) / 300.000 = 6,3 % exactly.
    let result = calc::simples_das("IV", 30_000_000, 2_500_000).expect("annex");
    assert_eq!(result.bracket, 2);
    assert_eq!(result.effective_ppm, 63_000);
    assert_eq!(result.das_cents, 157_500, "R$ 25.000,00 × 6,3 % = R$ 1.575,00");
    assert!(!result.above_limit);
    // Anexo III, RBT12 R$ 200.000,00 → 2ª faixa: (200.000 × 11,2 % − 9.360) / 200.000 = 6,52 %.
    let iii = calc::simples_das("III", 20_000_000, 1_000_000).expect("annex");
    assert_eq!((iii.bracket, iii.effective_ppm, iii.das_cents), (2, 65_200, 65_200));
}

#[test]
fn simples_crossing_a_band_is_continuous_and_the_limit_is_flagged() {
    let at_limit = calc::simples_das("IV", 36_000_000, 1_000_000).expect("annex");
    let past_limit = calc::simples_das("IV", 36_000_001, 1_000_000).expect("annex");
    assert_eq!((at_limit.bracket, past_limit.bracket), (2, 3));
    // R$ 360.000,00: 2ª faixa → (360.000 × 9 % − 8.100) / 360.000 = 6,75 %; the 3ª faixa gives the same to the cent.
    assert_eq!(at_limit.effective_ppm, 67_500);
    assert_eq!(at_limit.das_cents, past_limit.das_cents);
    let above = calc::simples_das("IV", 480_000_001, 1_000_000).expect("annex");
    assert!(above.above_limit);
    assert_eq!(above.bracket, 6);
    assert!(calc::simples_das("X", 0, 1).is_none());
}

fn presumido_rates() -> PresumidoRates {
    PresumidoRates {
        presumption_bps: 3200,
        irpj_bps: 1500,
        irpj_additional_bps: 1000,
        irpj_additional_threshold_cents: 2_000_000,
        csll_bps: 900,
        pis_bps: 65,
        cofins_bps: 300,
    }
}

#[test]
fn presumido_without_the_additional() {
    // R$ 50.000,00 of revenue: base 32 % = R$ 16.000,00, below the R$ 20.000,00 threshold.
    let result = calc::presumido(5_000_000, &presumido_rates());
    assert_eq!(result.base_cents, 1_600_000);
    assert_eq!(result.irpj_cents, 240_000);
    assert_eq!(result.irpj_additional_cents, 0);
    assert_eq!(result.csll_cents, 144_000);
    assert_eq!(result.pis_cents, 32_500);
    assert_eq!(result.cofins_cents, 150_000);
}

#[test]
fn presumido_with_the_additional() {
    // R$ 100.000,00: base R$ 32.000,00; additional 10 % of the R$ 12.000,00 above R$ 20.000,00.
    let result = calc::presumido(10_000_000, &presumido_rates());
    assert_eq!(result.base_cents, 3_200_000);
    assert_eq!(result.irpj_cents, 480_000);
    assert_eq!(result.irpj_additional_cents, 120_000);
    assert_eq!(result.csll_cents, 288_000);
    assert_eq!(result.pis_cents, 65_000);
    assert_eq!(result.cofins_cents, 300_000);
}

#[test]
fn rounding_is_half_up_once_per_tribute() {
    // R$ 10,00 × 0,65 % = 6,5 cents → 7. R$ 10,01 × 0,65 % = 6,5065 → 7. R$ 9,99 × 0,65 % = 6,4935 → 6.
    assert_eq!(calc::bps_of(1_000, 65), 7);
    assert_eq!(calc::bps_of(1_001, 65), 7);
    assert_eq!(calc::bps_of(999, 65), 6);
    assert_eq!(calc::bps_of(0, 65), 0);
    assert_eq!(calc::bps_of(-5, 65), 0);
}

#[test]
fn iss_is_a_rate_or_a_fixed_amount_per_professional() {
    assert_eq!(calc::iss(1_000_000, "aliquota", 500, 0, 1), 50_000);
    assert_eq!(calc::iss(1_000_000, "aliquota", 250, 0, 1), 25_000);
    // Sociedade uniprofissional: a fixed amount per professional, independent of revenue.
    assert_eq!(calc::iss(1_000_000, "fixo_profissional", 500, 18_000, 3), 54_000);
    assert_eq!(calc::iss(0, "fixo_profissional", 500, 18_000, 3), 54_000);
}

#[test]
fn csrf_split_always_adds_up_and_cofins_takes_the_remainder() {
    // 4,65 % = CSLL 1 % + PIS 0,65 % + COFINS 3 %.
    assert_eq!(calc::split_csrf(46_500), (10_000, 6_500, 30_000));
    assert_eq!(calc::split_csrf(2_325), (500, 325, 1_500));
    for total in [0, 1, 2, 7, 999, 1_000, 1_395, 123_457] {
        let (csll, pis, cofins) = calc::split_csrf(total);
        assert_eq!(csll + pis + cofins, total);
        assert!(csll >= 0 && pis >= 0 && cofins >= 0);
    }
    assert_eq!(calc::split_csrf(1_000), (215, 140, 645));
}

#[test]
fn due_dates_clamp_to_the_month_and_move_earlier_off_weekends() {
    // November 2026, DAS day 20 → 20/12/2026, a Sunday → Friday 18/12.
    assert_eq!(calc::due_date(date(2026, 11, 1), 20), Some(date(2026, 12, 18)));
    // Day 25 of December 2026 is a Friday: kept (holidays are a known gap).
    assert_eq!(calc::due_date(date(2026, 11, 1), 25), Some(date(2026, 12, 25)));
    // January 2027, day 31 → February has 28 days → Sunday 28/02/2027 → Friday 26/02.
    assert_eq!(calc::due_date(date(2027, 1, 1), 31), Some(date(2027, 2, 26)));
    // December rolls into the next year: 10/01/2027 is a Sunday → Friday 08/01.
    assert_eq!(calc::due_date(date(2026, 12, 1), 10), Some(date(2027, 1, 8)));
    // A weekday stays: 20/01/2027 is a Wednesday.
    assert_eq!(calc::due_date(date(2026, 12, 1), 20), Some(date(2027, 1, 20)));
}

#[test]
fn percentages_parse_to_basis_points() {
    assert_eq!(taxes::parse_percent_bps("5"), Some(500));
    assert_eq!(taxes::parse_percent_bps("2,5"), Some(250));
    assert_eq!(taxes::parse_percent_bps("0.65"), Some(65));
    assert_eq!(taxes::parse_percent_bps(" 4,65% "), Some(465));
    assert_eq!(taxes::parse_percent_bps("100"), Some(10_000));
    assert_eq!(taxes::parse_percent_bps("100,01"), None);
    assert_eq!(taxes::parse_percent_bps("1,234"), None);
    assert_eq!(taxes::parse_percent_bps("-1"), None);
    assert_eq!(taxes::parse_percent_bps(""), None);
}
